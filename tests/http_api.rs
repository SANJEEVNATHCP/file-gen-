use std::sync::Arc;

use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
    Router,
};
use filework_backend::{config::AppConfig, engines, http, http::AppState, registry::TaskRegistry};
use serde_json::{json, Value};
use tokio::sync::Semaphore;
use tower::ServiceExt;

const BOUNDARY: &str = "fileflow-integration-boundary";

fn config(max_bytes: u64) -> AppConfig {
    AppConfig {
        bind_addr: "127.0.0.1:3000".parse().unwrap(),
        max_file_size_bytes: max_bytes,
        allowed_origin: None,
        max_concurrent_tasks: 2,
        task_timeout_seconds: 10,
        spreadsheet_concurrency: 2,
    }
}

fn app(max_bytes: u64) -> Router {
    http::router(
        AppState::new(
            config(max_bytes),
            Arc::new(TaskRegistry::new()),
            Arc::new(Semaphore::new(2)),
        )
        .unwrap(),
    )
}

fn app_with_registry(max_bytes: u64) -> Router {
    let mut registry = TaskRegistry::new();
    engines::register_processors(&mut registry, max_bytes).unwrap();
    http::router(
        AppState::new(
            config(max_bytes),
            Arc::new(registry),
            Arc::new(Semaphore::new(2)),
        )
        .unwrap(),
    )
}

fn upload_request(name: &str, content: &str) -> Request<Body> {
    let body = format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n{content}\r\n--{BOUNDARY}--\r\n"
    );
    Request::post("/api/files/upload")
        .header(
            "content-type",
            format!("multipart/form-data; boundary={BOUNDARY}"),
        )
        .body(Body::from(body))
        .unwrap()
}

fn upload_bytes_request(name: &str, bytes: Vec<u8>) -> Request<Body> {
    let mut body = format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(&bytes);
    body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    Request::post("/api/files/upload")
        .header(
            "content-type",
            format!("multipart/form-data; boundary={BOUNDARY}"),
        )
        .body(Body::from(body))
        .unwrap()
}

fn execute_request(task: &str, parts: &[(&str, Option<&str>, &str)]) -> Request<Body> {
    let mut body = String::new();
    for (name, filename, value) in parts {
        body.push_str(&format!("--{BOUNDARY}\r\n"));
        match filename {
            Some(filename) => body.push_str(&format!(
                "Content-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
            )),
            None => body.push_str(&format!(
                "Content-Disposition: form-data; name=\"{name}\"\r\n\r\n"
            )),
        }
        body.push_str(value);
        body.push_str("\r\n");
    }
    body.push_str(&format!("--{BOUNDARY}--\r\n"));
    Request::post(format!("/api/tasks/{task}/execute"))
        .header(
            "content-type",
            format!("multipart/form-data; boundary={BOUNDARY}"),
        )
        .body(Body::from(body))
        .unwrap()
}

async fn send(app: Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 8 * 1024 * 1024)
        .await
        .unwrap();
    let json = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, json)
}

async fn upload(app: &Router, name: &str, content: &str) -> String {
    let (status, body) = send(app.clone(), upload_request(name, content)).await;
    assert_eq!(status, StatusCode::CREATED, "upload failed: {body}");
    body["data"]["file"]["fileId"]
        .as_str()
        .expect("file ID should be returned")
        .to_owned()
}

fn calculation(file_id: &str, operation: Value, mode: &str) -> Value {
    json!({
        "worksheet": "Sheet1",
        "has_headers": true,
        "numeric_policy": { "missing": "skip", "invalid": "error" },
        "operation": operation,
        "output": {
            "mode": mode,
            "format": "csv",
            "preview_limit": 10,
            "numeric_precision": 2
        },
        "file_id": file_id
    })
}

#[tokio::test]
async fn uploads_reports_metadata_preview_and_searches_a_csv() {
    let app = app(1024 * 1024);
    let id = upload(
        &app,
        "sales.csv",
        "department,amount\nIT,10\nHR,20\nIT,30\n",
    )
    .await;

    let (status, body) = send(
        app.clone(),
        Request::get(format!("/api/files/{id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["filename"], "sales.csv");
    assert_eq!(body["data"]["sizeBytes"], 36);

    let (status, body) = send(
        app.clone(),
        Request::get(format!("/api/spreadsheet/{id}/metadata"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["activeWorksheet"], "Sheet1");
    assert_eq!(body["data"]["rowCount"], 3);
    assert_eq!(body["data"]["columnCount"], 2);
    assert_eq!(
        body["data"]["columnHeaders"],
        json!(["department", "amount"])
    );

    let (status, body) = send(
        app.clone(),
        Request::get(format!("/api/spreadsheet/{id}/preview?offset=1&limit=2"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["offset"], 1);
    assert_eq!(body["data"]["rows"].as_array().unwrap().len(), 2);

    let (status, body) = send(
        app.clone(),
        Request::get(format!(
            "/api/spreadsheet/{id}/preview?worksheet=Sheet1&search=IT"
        ))
        .body(Body::empty())
        .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["data_rows"], 2);

    for query in ["limit=0", "limit=501", "offset=999"] {
        let (status, _) = send(
            app.clone(),
            Request::get(format!("/api/spreadsheet/{id}/preview?{query}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert!(
            status == StatusCode::UNPROCESSABLE_ENTITY || status == StatusCode::BAD_REQUEST,
            "invalid pagination {query} returned {status}"
        );
    }
    let (status, _) = send(
        app.clone(),
        Request::get(format!("/api/spreadsheet/{id}/preview?worksheet=Missing"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, _) = send(
        app.clone(),
        Request::delete(format!("/api/files/{id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        app,
        Request::get(format!("/api/files/{id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn calculator_exposes_all_operation_groups_and_result_lifecycle() {
    let app = app(1024 * 1024);
    let id = upload(
        &app,
        "sales.csv",
        "department,amount,score\nIT,10,5\nHR,20,3\nIT,30,4\n",
    )
    .await;

    let aggregate = json!({ "operation": "aggregate", "metric": "sum", "column": { "kind": "index", "value": 2 } });
    let (status, body) = send(
        app.clone(),
        Request::post(format!("/api/spreadsheet/{id}/calculate"))
            .header("content-type", "application/json")
            .body(Body::from(
                calculation(&id, aggregate, "summary").to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "calculation failed: {body}");
    assert_eq!(body["data"]["calculation"]["values"]["value"], 60.0);
    let result_id = body["data"]["resultId"].as_str().unwrap().to_owned();

    let cases = vec![
        (
            json!({
                "operation": "conditional_aggregate",
                "metric": "count",
                "value_column": null,
                "conditions": {
                    "type": "predicate",
                    "column": { "kind": "index", "value": 1 },
                    "operator": "equals",
                    "value": { "kind": "text", "value": "IT" }
                }
            }),
            "summary",
        ),
        (
            json!({
                "operation": "category_analysis",
                "group_by": [{ "kind": "index", "value": 1 }],
                "value_column": { "kind": "index", "value": 2 },
                "missing_policy": "omit",
                "normalization": {},
                "mappings": [],
                "rare_count_below": null
            }),
            "grouped",
        ),
        (
            json!({
                "operation": "statistics",
                "column": { "kind": "index", "value": 2 },
                "percentiles": [50.0],
                "outlier_method": "tukey_iqr"
            }),
            "summary",
        ),
        (
            json!({
                "operation": "correlation",
                "left": { "kind": "index", "value": 2 },
                "right": { "kind": "index", "value": 3 }
            }),
            "summary",
        ),
        (
            json!({
                "operation": "formula",
                "expression": {
                    "kind": "call",
                    "value": {
                        "function": "sum",
                        "args": { "kind": "column", "value": { "kind": "index", "value": 2 } }
                    }
                }
            }),
            "summary",
        ),
    ];
    for (operation, mode) in cases {
        let (status, body) = send(
            app.clone(),
            Request::post(format!("/api/spreadsheet/{id}/calculate"))
                .header("content-type", "application/json")
                .body(Body::from(calculation(&id, operation, mode).to_string()))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "operation failed: {body}");
        assert_eq!(body["success"], true);
        assert!(body["data"]["calculation"].is_object());
    }

    let invalid_cases = vec![
        json!({ "operation": "aggregate", "metric": "sum", "column": { "kind": "index", "value": 99 } }),
        json!({ "operation": "statistics", "column": { "kind": "name", "value": "missing" }, "percentiles": [], "outlier_method": "tukey_iqr" }),
    ];
    for operation in invalid_cases {
        let (status, _) = send(
            app.clone(),
            Request::post(format!("/api/spreadsheet/{id}/calculate"))
                .header("content-type", "application/json")
                .body(Body::from(
                    calculation(&id, operation, "summary").to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }

    let mut unknown_worksheet = calculation(
        &id,
        json!({ "operation": "aggregate", "metric": "sum", "column": { "kind": "index", "value": 2 } }),
        "summary",
    );
    unknown_worksheet["worksheet"] = json!("Missing");
    let (status, _) = send(
        app.clone(),
        Request::post(format!("/api/spreadsheet/{id}/calculate"))
            .header("content-type", "application/json")
            .body(Body::from(unknown_worksheet.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let invalid_id = upload(&app, "invalid.csv", "department,amount\nIT,not-a-number\n").await;
    let bad_value = json!({ "operation": "aggregate", "metric": "sum", "column": { "kind": "index", "value": 2 } });
    let (status, _) = send(
        app.clone(),
        Request::post(format!("/api/spreadsheet/{invalid_id}/calculate"))
            .header("content-type", "application/json")
            .body(Body::from(
                calculation(&invalid_id, bad_value, "summary").to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, body) = send(
        app.clone(),
        Request::get(format!("/api/results/{result_id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["status"], "completed");
    assert_eq!(body["data"]["output"]["filename"], "calculation-result.csv");

    let response = app
        .clone()
        .oneshot(
            Request::get(format!("/api/results/{result_id}/download"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()["content-type"],
        "text/csv; charset=utf-8"
    );
    assert!(response.headers()["content-disposition"]
        .to_str()
        .unwrap()
        .starts_with("attachment; filename="));

    let (status, _) = send(
        app.clone(),
        Request::delete(format!("/api/results/{result_id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        app,
        Request::get(format!("/api/results/{result_id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn lists_and_executes_registered_tasks() {
    let app = app_with_registry(1024 * 1024);
    let (status, body) = send(
        app.clone(),
        Request::get("/api/tasks").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["total"], 60);
    assert_eq!(body["data"]["tasks"].as_array().unwrap().len(), 60);
    assert!(body["data"]["tasks"][0]["taskId"].is_string());

    let (status, body) = send(
        app.clone(),
        execute_request(
            "csv.cleaner",
            &[
                (
                    "file",
                    Some("sales.csv"),
                    " department , amount \n IT , 10 \n",
                ),
                ("parameters", None, "{\"has_headers\":true}"),
            ],
        ),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "execution failed: {body}");
    assert_eq!(body["data"]["status"], "completed");
    assert_eq!(body["data"]["taskId"], "csv.cleaner");
    let result_id = body["data"]["resultId"].as_str().unwrap();
    let (status, _) = send(
        app.clone(),
        Request::get(format!("/api/results/{result_id}/download"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = send(
        app.clone(),
        execute_request("does.not_exist", &[("file", Some("a.csv"), "a\n1\n")]),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = send(
        app.clone(),
        execute_request("csv.cleaner", &[("parameters", None, "{}")]),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = send(
        app.clone(),
        execute_request(
            "csv.cleaner",
            &[
                ("file", Some("a.csv"), "not json"),
                ("parameters", None, "not json"),
            ],
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, _) = send(
        app,
        execute_request(
            "csv.cleaner",
            &[
                ("file", Some("a.csv"), "a\n1\n"),
                ("file", Some("b.csv"), "a\n2\n"),
            ],
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn accepts_a_valid_xlsx_upload_and_reports_its_worksheet() {
    let path = std::env::temp_dir().join(format!(
        "fileflow-http-xlsx-{}-{}.xlsx",
        std::process::id(),
        rand::random::<u64>()
    ));
    let mut workbook = rust_xlsxwriter::Workbook::new();
    let worksheet = workbook.add_worksheet();
    worksheet.set_name("Sales").unwrap();
    worksheet.write_string(0, 0, "Amount").unwrap();
    worksheet.write_number(1, 0, 12.5).unwrap();
    workbook.save(&path).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let _ = std::fs::remove_file(&path);

    let app = app(1024 * 1024);
    let (status, body) = send(app.clone(), upload_bytes_request("sales.xlsx", bytes)).await;
    assert_eq!(status, StatusCode::CREATED, "xlsx upload failed: {body}");
    let id = body["data"]["file"]["fileId"].as_str().unwrap();

    let (status, body) = send(
        app,
        Request::get(format!("/api/spreadsheet/{id}/metadata"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["activeWorksheet"], "Sales");
    assert_eq!(body["data"]["rowCount"], 1);
}

#[tokio::test]
async fn rejects_invalid_identifiers_and_cross_workspace_access() {
    let owner = app(1024 * 1024);
    let other = app(1024 * 1024);
    let id = upload(&owner, "notes.txt", "hello\n").await;

    let (status, _) = send(
        other,
        Request::get(format!("/api/files/{id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    for path in [
        "/api/files/not-an-id",
        "/api/results/0123456789abcdef0123456789abzz",
        "/api/files/..%2Fsecret",
    ] {
        let (status, _) = send(app(1024), Request::get(path).body(Body::empty()).unwrap()).await;
        assert!(
            status == StatusCode::BAD_REQUEST || status == StatusCode::NOT_FOUND,
            "{path} returned {status}"
        );
    }
}

#[tokio::test]
async fn cors_preflight_is_limited_to_one_configured_origin() {
    let mut app_config = config(1024 * 1024);
    app_config.allowed_origin = Some("https://frontend.example".to_owned());
    let state = AppState::new(
        app_config,
        Arc::new(TaskRegistry::new()),
        Arc::new(Semaphore::new(2)),
    )
    .unwrap();
    let app = http::router(state);

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("OPTIONS")
                .uri("/api/tasks")
                .header("origin", "https://frontend.example")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        response.headers()["access-control-allow-origin"],
        "https://frontend.example"
    );

    let response = app
        .oneshot(
            Request::builder()
                .method("OPTIONS")
                .uri("/api/tasks")
                .header("origin", "https://evil.example")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(response
        .headers()
        .get("access-control-allow-origin")
        .is_none());
}
