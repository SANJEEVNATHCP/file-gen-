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
        dev_allowed_origin: None,
        max_concurrent_tasks: 2,
        task_timeout_seconds: 10,
        spreadsheet_concurrency: 2,
        storage_root: None,
        artifact_ttl_seconds: 1800,
        cleanup_interval_seconds: 60,
        blob_token: None,
        blob_api_base: None,
        cron_secret: None,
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

fn execute_bytes_request(
    task: &str,
    files: &[(&str, &str, &[u8])],
    parameters: Option<&str>,
) -> Request<Body> {
    let mut body = Vec::new();
    for (field_name, filename, bytes) in files {
        body.extend_from_slice(
            format!(
                "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{field_name}\"; filename=\"{filename}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n");
    }
    if let Some(params) = parameters {
        body.extend_from_slice(
            format!(
                "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"parameters\"\r\n\r\n{params}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    Request::post(format!("/api/tasks/{task}/execute"))
        .header(
            "content-type",
            format!("multipart/form-data; boundary={BOUNDARY}"),
        )
        .body(Body::from(body))
        .unwrap()
}

async fn download_bytes(app: &Router, url: &str) -> Vec<u8> {
    let response = app
        .clone()
        .oneshot(Request::get(url).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK, "download failed: {url}");
    to_bytes(response.into_body(), 8 * 1024 * 1024)
        .await
        .unwrap()
        .to_vec()
}

#[tokio::test]
async fn executes_tasks_across_all_eight_categories_and_exposes_metadata() {
    let app = app_with_registry(2 * 1024 * 1024);

    // 1. Verify rich metadata for all 60 tasks
    let (status, list_body) = send(
        app.clone(),
        Request::get("/api/tasks").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let tasks = list_body["data"]["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 60);
    for task in tasks {
        assert!(task["taskId"].is_string());
        assert!(task["displayName"].is_string());
        assert!(task["description"].is_string());
        assert!(task["inputFiles"]["minFiles"].is_u64());
        assert!(task["parameters"].is_array());
        assert!(task["defaultConfiguration"].is_object());
        assert!(task["outputDescription"].is_string());
        assert!(task["workflowCompatible"].is_boolean());
    }
    let images_to_pdf = tasks
        .iter()
        .find(|t| t["taskId"] == "pdf.images_to_pdf")
        .unwrap();
    assert_eq!(images_to_pdf["supportsMultipleInputs"], true);
    assert_eq!(
        images_to_pdf["supportedInputFormats"],
        json!(["png", "jpg", "jpeg", "webp"])
    );

    // 2. Image -> PDF (pdf.images_to_pdf) & PDF Compress (pdf.compress)
    let mut png_bytes = Vec::new();
    let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 20, 30, 255]));
    image::DynamicImage::ImageRgba8(img)
        .write_to(
            &mut std::io::Cursor::new(&mut png_bytes),
            image::ImageFormat::Png,
        )
        .unwrap();

    let (status, body) = send(
        app.clone(),
        execute_bytes_request(
            "pdf.images_to_pdf",
            &[("file", "tiny.png", &png_bytes)],
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "pdf.images_to_pdf: {body}");
    let pdf_bytes = download_bytes(&app, body["data"]["downloadUrls"][0].as_str().unwrap()).await;
    assert!(pdf_bytes.starts_with(b"%PDF-"));

    let (status, body) = send(
        app.clone(),
        execute_bytes_request("pdf.compress", &[("file", "in.pdf", &pdf_bytes)], None),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "pdf.compress: {body}");
    let compressed_pdf =
        download_bytes(&app, body["data"]["downloadUrls"][0].as_str().unwrap()).await;
    assert!(compressed_pdf.starts_with(b"%PDF-"));

    // 3. Image Resize (image.resize)
    let (status, body) = send(
        app.clone(),
        execute_bytes_request(
            "image.resize",
            &[("file", "tiny.png", &png_bytes)],
            Some(r#"{"width":8,"height":8}"#),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "image.resize: {body}");
    let resized_png = download_bytes(&app, body["data"]["downloadUrls"][0].as_str().unwrap()).await;
    assert!(resized_png.starts_with(&[137, 80, 78, 71]));

    // 4. CSV -> Excel (csv.to_excel) & Spreadsheet -> CSV (spreadsheet.to_csv)
    let (status, body) = send(
        app.clone(),
        execute_request("csv.to_excel", &[("file", Some("data.csv"), "a,b\n1,2\n")]),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "csv.to_excel: {body}");
    let xlsx_bytes = download_bytes(&app, body["data"]["downloadUrls"][0].as_str().unwrap()).await;
    assert!(xlsx_bytes.starts_with(b"PK"));

    let (status, body) = send(
        app.clone(),
        execute_bytes_request(
            "spreadsheet.to_csv",
            &[("file", "data.xlsx", &xlsx_bytes)],
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "spreadsheet.to_csv: {body}");
    let csv_bytes = download_bytes(&app, body["data"]["downloadUrls"][0].as_str().unwrap()).await;
    assert_eq!(String::from_utf8_lossy(&csv_bytes).trim(), "a,b\n1,2");

    // 5. Word Cleaner (word.cleaner)
    let docx_path = std::env::temp_dir().join(format!(
        "fileflow-http-docx-{}-{}.docx",
        std::process::id(),
        rand::random::<u64>()
    ));
    let mut doc = rdocx::Document::new();
    doc.add_paragraph("  Hello Word  ");
    doc.save(&docx_path).unwrap();
    let docx_bytes = std::fs::read(&docx_path).unwrap();
    let _ = std::fs::remove_file(&docx_path);

    let (status, body) = send(
        app.clone(),
        execute_bytes_request("word.cleaner", &[("file", "doc.docx", &docx_bytes)], None),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "word.cleaner: {body}");

    // 6. PowerPoint Splitter (powerpoint.splitter)
    let pptx_path = std::env::temp_dir().join(format!(
        "fileflow-http-pptx-{}-{}.pptx",
        std::process::id(),
        rand::random::<u64>()
    ));
    let mut pres = pptx::Presentation::new().unwrap();
    let layout = pres.slide_layouts().unwrap()[0].clone();
    pres.add_slide(&layout).unwrap();
    pres.save(&pptx_path).unwrap();
    let pptx_bytes = std::fs::read(&pptx_path).unwrap();
    let _ = std::fs::remove_file(&pptx_path);

    let (status, body) = send(
        app.clone(),
        execute_bytes_request(
            "powerpoint.splitter",
            &[("file", "deck.pptx", &pptx_bytes)],
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "powerpoint.splitter: {body}");

    // 7. Archive Create & List (archive.zip_creator, archive.content_listing)
    let (status, body) = send(
        app.clone(),
        execute_bytes_request(
            "archive.zip_creator",
            &[
                ("files", "one.txt", b"hello"),
                ("files", "two.txt", b"world"),
            ],
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "archive.zip_creator: {body}");
    let zip_bytes = download_bytes(&app, body["data"]["downloadUrls"][0].as_str().unwrap()).await;
    assert!(zip_bytes.starts_with(b"PK"));

    let (status, body) = send(
        app.clone(),
        execute_bytes_request(
            "archive.content_listing",
            &[("file", "pack.zip", &zip_bytes)],
            None,
        ),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::ACCEPTED,
        "archive.content_listing: {body}"
    );
    let listing = download_bytes(&app, body["data"]["downloadUrls"][0].as_str().unwrap()).await;
    let listing_text = String::from_utf8_lossy(&listing);
    assert!(listing_text.contains("one.txt") && listing_text.contains("two.txt"));

    // 8. Text Merger & Converter (text.merger, text.format_converter)
    let (status, body) = send(
        app.clone(),
        execute_bytes_request(
            "text.merger",
            &[("files", "a.txt", b"alpha"), ("files", "b.txt", b"beta")],
            Some(r#"{"separator":" | "}"#),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "text.merger: {body}");
    let merged_txt = download_bytes(&app, body["data"]["downloadUrls"][0].as_str().unwrap()).await;
    assert_eq!(String::from_utf8_lossy(&merged_txt), "alpha | beta");

    let (status, body) = send(
        app.clone(),
        execute_bytes_request(
            "text.format_converter",
            &[("file", "note.txt", b"hi <world>")],
            Some(r#"{"output_format":"html"}"#),
        ),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::ACCEPTED,
        "text.format_converter: {body}"
    );
    let html_bytes = download_bytes(&app, body["data"]["downloadUrls"][0].as_str().unwrap()).await;
    assert!(String::from_utf8_lossy(&html_bytes).contains("&lt;world&gt;"));
}

fn build_test_pdf_bytes(page_count: usize, embed_image: bool) -> Vec<u8> {
    use lopdf::{content::Content, content::Operation, dictionary, Document, Object, Stream};
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
    });
    let mut image_id = None;
    if embed_image {
        let mut png_bytes = Vec::new();
        let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([200, 50, 50, 255]));
        image::DynamicImage::ImageRgba8(img)
            .write_to(
                &mut std::io::Cursor::new(&mut png_bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        let xobject = Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => 2,
                "Height" => 2,
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => 8,
            },
            vec![200, 50, 50, 200, 50, 50, 200, 50, 50, 200, 50, 50],
        );
        image_id = Some(doc.add_object(xobject));
    }

    let mut kids = Vec::new();
    for i in 0..page_count {
        let mut ops = vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F1".into(), 12.into()]),
            Operation::new("Td", vec![50.into(), 700.into()]),
            Operation::new(
                "Tj",
                vec![Object::string_literal(format!("Page {}", i + 1))],
            ),
            Operation::new("ET", vec![]),
        ];
        if image_id.is_some() && i == 0 {
            ops.push(Operation::new("q", vec![]));
            ops.push(Operation::new(
                "cm",
                vec![
                    20.into(),
                    0.into(),
                    0.into(),
                    20.into(),
                    50.into(),
                    650.into(),
                ],
            ));
            ops.push(Operation::new("Do", vec!["Im1".into()]));
            ops.push(Operation::new("Q", vec![]));
        }
        let content_bytes = Content { operations: ops }.encode().unwrap();
        let content_id = doc.add_object(Stream::new(dictionary! {}, content_bytes));
        let mut xobjects = lopdf::Dictionary::new();
        if let Some(img_id) = image_id {
            xobjects.set("Im1", img_id);
        }
        let resources_id = doc.add_object(dictionary! {
            "Font" => dictionary! { "F1" => font_id },
            "XObject" => xobjects,
        });
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Resources" => resources_id,
            "Contents" => content_id,
        });
        kids.push(page_id.into());
    }
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => page_count as i64,
        }),
    );
    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}

async fn run_and_download(
    app: &Router,
    task_id: &str,
    files: &[(&str, &str, &[u8])],
    parameters: Option<&str>,
) -> Vec<Vec<u8>> {
    let (status, body) = send(
        app.clone(),
        execute_bytes_request(task_id, files, parameters),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{task_id} failed: {body}");
    assert_eq!(body["data"]["status"], "completed", "{task_id} status");
    let urls = body["data"]["downloadUrls"].as_array().unwrap();
    assert!(!urls.is_empty(), "{task_id} returned no downloadUrls");
    let mut outputs = Vec::with_capacity(urls.len());
    for url in urls {
        let bytes = download_bytes(app, url.as_str().unwrap()).await;
        assert!(!bytes.is_empty(), "{task_id} returned empty download");
        outputs.push(bytes);
    }
    outputs
}

#[tokio::test]
async fn executes_all_sixty_registered_tasks_via_http_api() {
    let app = app_with_registry(4 * 1024 * 1024);
    let mut verified_count = 0usize;

    // --- 1. PDF (15 tasks) ---
    let pdf_2 = build_test_pdf_bytes(2, false);
    let pdf_img = build_test_pdf_bytes(1, true);
    let mut png_bytes = Vec::new();
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        4,
        4,
        image::Rgba([10, 20, 30, 255]),
    ))
    .write_to(
        &mut std::io::Cursor::new(&mut png_bytes),
        image::ImageFormat::Png,
    )
    .unwrap();

    for (task_id, files, params, prefix) in [
        (
            "pdf.compress",
            vec![("file", "a.pdf", pdf_2.as_slice())],
            None,
            b"%PDF-".as_slice(),
        ),
        (
            "pdf.merge",
            vec![
                ("files", "a.pdf", pdf_2.as_slice()),
                ("files", "b.pdf", pdf_2.as_slice()),
            ],
            None,
            b"%PDF-".as_slice(),
        ),
        (
            "pdf.split",
            vec![("file", "a.pdf", pdf_2.as_slice())],
            None,
            b"%PDF-".as_slice(),
        ),
        (
            "pdf.extract_pages",
            vec![("file", "a.pdf", pdf_2.as_slice())],
            Some(r#"{"pages":[1]}"#),
            b"%PDF-".as_slice(),
        ),
        (
            "pdf.delete_pages",
            vec![("file", "a.pdf", pdf_2.as_slice())],
            Some(r#"{"pages":[2]}"#),
            b"%PDF-".as_slice(),
        ),
        (
            "pdf.rotate_pages",
            vec![("file", "a.pdf", pdf_2.as_slice())],
            Some(r#"{"degrees":90}"#),
            b"%PDF-".as_slice(),
        ),
        (
            "pdf.reorder_pages",
            vec![("file", "a.pdf", pdf_2.as_slice())],
            Some(r#"{"order":[2,1]}"#),
            b"%PDF-".as_slice(),
        ),
        (
            "pdf.add_page_numbers",
            vec![("file", "a.pdf", pdf_2.as_slice())],
            Some(r#"{"start":1}"#),
            b"%PDF-".as_slice(),
        ),
        (
            "pdf.add_watermark",
            vec![("file", "a.pdf", pdf_2.as_slice())],
            Some(r#"{"text":"DRAFT"}"#),
            b"%PDF-".as_slice(),
        ),
        (
            "pdf.remove_metadata",
            vec![("file", "a.pdf", pdf_2.as_slice())],
            None,
            b"%PDF-".as_slice(),
        ),
        (
            "pdf.to_images",
            vec![("file", "a.pdf", pdf_2.as_slice())],
            None,
            b"\x89PNG".as_slice(),
        ),
        (
            "pdf.images_to_pdf",
            vec![("file", "a.png", png_bytes.as_slice())],
            None,
            b"%PDF-".as_slice(),
        ),
        (
            "pdf.extract_images",
            vec![("file", "img.pdf", pdf_img.as_slice())],
            None,
            b"\x89PNG".as_slice(),
        ),
        (
            "pdf.page_size_conversion",
            vec![("file", "a.pdf", pdf_2.as_slice())],
            Some(r#"{"size":"a4"}"#),
            b"%PDF-".as_slice(),
        ),
        (
            "pdf.protect",
            vec![("file", "a.pdf", pdf_2.as_slice())],
            Some(r#"{"password":"secret123"}"#),
            b"%PDF-".as_slice(),
        ),
    ] {
        let outs = run_and_download(&app, task_id, &files, params).await;
        assert!(outs[0].starts_with(prefix), "{task_id} invalid magic bytes");
        verified_count += 1;
    }

    // --- 2. Image (10 tasks) ---
    for (task_id, files, params, prefix) in [
        (
            "image.compress",
            vec![("file", "a.png", png_bytes.as_slice())],
            None,
            b"\x89PNG".as_slice(),
        ),
        (
            "image.resize",
            vec![("file", "a.png", png_bytes.as_slice())],
            Some(r#"{"width":8,"height":8}"#),
            b"\x89PNG".as_slice(),
        ),
        (
            "image.convert_format",
            vec![("file", "a.png", png_bytes.as_slice())],
            Some(r#"{"format":"webp"}"#),
            b"RIFF".as_slice(),
        ),
        (
            "image.crop",
            vec![("file", "a.png", png_bytes.as_slice())],
            Some(r#"{"x":0,"y":0,"width":2,"height":2}"#),
            b"\x89PNG".as_slice(),
        ),
        (
            "image.rotate",
            vec![("file", "a.png", png_bytes.as_slice())],
            Some(r#"{"degrees":90}"#),
            b"\x89PNG".as_slice(),
        ),
        (
            "image.flip",
            vec![("file", "a.png", png_bytes.as_slice())],
            Some(r#"{"axis":"horizontal"}"#),
            b"\x89PNG".as_slice(),
        ),
        (
            "image.background_color",
            vec![("file", "a.png", png_bytes.as_slice())],
            Some(r##"{"color":"#ffffff"}"##),
            b"\x89PNG".as_slice(),
        ),
        (
            "image.grayscale",
            vec![("file", "a.png", png_bytes.as_slice())],
            None,
            b"\x89PNG".as_slice(),
        ),
        (
            "image.bulk_rename",
            vec![
                ("files", "a.png", png_bytes.as_slice()),
                ("files", "b.png", png_bytes.as_slice()),
            ],
            Some(r#"{"base_name":"pic"}"#),
            b"\x89PNG".as_slice(),
        ),
        (
            "image.remove_metadata",
            vec![("file", "a.png", png_bytes.as_slice())],
            None,
            b"\x89PNG".as_slice(),
        ),
    ] {
        let outs = run_and_download(&app, task_id, &files, params).await;
        assert!(outs[0].starts_with(prefix), "{task_id} invalid magic bytes");
        verified_count += 1;
    }

    // --- 3. Spreadsheet (10 tasks) ---
    let xlsx_path = std::env::temp_dir().join(format!(
        "fileflow-all60-{}-{}.xlsx",
        std::process::id(),
        rand::random::<u64>()
    ));
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws1 = wb.add_worksheet();
    ws1.set_name("Sheet1").unwrap();
    ws1.write_string(0, 0, "Name").unwrap();
    ws1.write_string(0, 1, "Score").unwrap();
    ws1.write_string(1, 0, "Alice Smith").unwrap();
    ws1.write_number(1, 1, 10.0).unwrap();
    ws1.write_string(2, 0, "Alice Smith").unwrap();
    ws1.write_number(2, 1, 10.0).unwrap();
    ws1.write_string(3, 0, "Bob Jones").unwrap();
    ws1.write_number(3, 1, 20.0).unwrap();
    let ws2 = wb.add_worksheet();
    ws2.set_name("Sheet2").unwrap();
    ws2.write_string(0, 0, "Name").unwrap();
    ws2.write_string(0, 1, "Score").unwrap();
    ws2.write_string(1, 0, "Cara Lee").unwrap();
    ws2.write_number(1, 1, 30.0).unwrap();
    wb.save(&xlsx_path).unwrap();
    let xlsx_bytes = std::fs::read(&xlsx_path).unwrap();
    let _ = std::fs::remove_file(&xlsx_path);

    for (task_id, params, prefix) in [
        ("spreadsheet.cleaner", None, b"PK".as_slice()),
        ("spreadsheet.remove_duplicate_rows", None, b"PK".as_slice()),
        (
            "spreadsheet.split_column",
            Some(r#"{"column":"Name","separator":" "}"#),
            b"PK".as_slice(),
        ),
        (
            "spreadsheet.merge_columns",
            Some(r#"{"columns":["Name","Score"],"separator":"-"}"#),
            b"PK".as_slice(),
        ),
        (
            "spreadsheet.sort",
            Some(r#"{"column":"Score","order":"desc"}"#),
            b"PK".as_slice(),
        ),
        (
            "spreadsheet.remove_empty_rows_columns",
            None,
            b"PK".as_slice(),
        ),
        ("spreadsheet.merge_sheets", None, b"PK".as_slice()),
        ("spreadsheet.split_sheets", None, b"PK".as_slice()),
        (
            "spreadsheet.extract_sheet",
            Some(r#"{"sheet":"Sheet2"}"#),
            b"PK".as_slice(),
        ),
        ("spreadsheet.to_csv", None, b"Name,Score".as_slice()),
    ] {
        let outs = run_and_download(
            &app,
            task_id,
            &[("file", "book.xlsx", xlsx_bytes.as_slice())],
            params,
        )
        .await;
        assert!(outs[0].starts_with(prefix), "{task_id} unexpected output");
        verified_count += 1;
    }

    // --- 4. CSV (7 tasks) ---
    let csv_data = b"Name,Score\nAlice Smith,10\nAlice Smith,10\nBob Jones,20\n";
    for (task_id, params, prefix) in [
        ("csv.cleaner", None, b"Name,Score".as_slice()),
        ("csv.remove_duplicate_rows", None, b"Name,Score".as_slice()),
        (
            "csv.split_column",
            Some(r#"{"column":"Name","separator":" "}"#),
            b"Name_1".as_slice(),
        ),
        (
            "csv.merge_columns",
            Some(r#"{"columns":["Name","Score"],"separator":"-"}"#),
            b"".as_slice(),
        ),
        (
            "csv.convert_delimiter",
            Some(r#"{"from_delimiter":",","to_delimiter":";"}"#),
            b"Name;Score".as_slice(),
        ),
        (
            "csv.sort",
            Some(r#"{"column":"Score","order":"desc"}"#),
            b"Name,Score".as_slice(),
        ),
        ("csv.to_excel", None, b"PK".as_slice()),
    ] {
        let outs = run_and_download(
            &app,
            task_id,
            &[("file", "data.csv", csv_data.as_slice())],
            params,
        )
        .await;
        assert!(outs[0].starts_with(prefix), "{task_id} unexpected output");
        verified_count += 1;
    }

    // --- 5. Word (7 tasks) ---
    let docx_path = std::env::temp_dir().join(format!(
        "fileflow-all60-{}-{}.docx",
        std::process::id(),
        rand::random::<u64>()
    ));
    let mut doc = rdocx::Document::new();
    doc.add_paragraph("First paragraph");
    doc.save(&docx_path).unwrap();
    let docx_bytes = std::fs::read(&docx_path).unwrap();
    let _ = std::fs::remove_file(&docx_path);

    for (task_id, files, params, prefix) in [
        (
            "word.merger",
            vec![
                ("files", "a.docx", docx_bytes.as_slice()),
                ("files", "b.docx", docx_bytes.as_slice()),
            ],
            None,
            b"PK".as_slice(),
        ),
        (
            "word.splitter",
            vec![("file", "a.docx", docx_bytes.as_slice())],
            None,
            b"PK".as_slice(),
        ),
        (
            "word.format_converter",
            vec![("file", "a.docx", docx_bytes.as_slice())],
            Some(r#"{"format":"txt"}"#),
            b"First paragraph".as_slice(),
        ),
        (
            "word.page_numbering",
            vec![("file", "a.docx", docx_bytes.as_slice())],
            None,
            b"PK".as_slice(),
        ),
        (
            "word.header_footer_editor",
            vec![("file", "a.docx", docx_bytes.as_slice())],
            Some(r#"{"location":"header","text":"Top"}"#),
            b"PK".as_slice(),
        ),
        (
            "word.metadata_remover",
            vec![("file", "a.docx", docx_bytes.as_slice())],
            None,
            b"PK".as_slice(),
        ),
        (
            "word.cleaner",
            vec![("file", "a.docx", docx_bytes.as_slice())],
            None,
            b"PK".as_slice(),
        ),
    ] {
        let outs = run_and_download(&app, task_id, &files, params).await;
        assert!(outs[0].starts_with(prefix), "{task_id} unexpected output");
        verified_count += 1;
    }

    // --- 6. PowerPoint (4 tasks) ---
    let pptx_path = std::env::temp_dir().join(format!(
        "fileflow-all60-{}-{}.pptx",
        std::process::id(),
        rand::random::<u64>()
    ));
    let mut pres = pptx::Presentation::new().unwrap();
    let layout = pres.slide_layouts().unwrap()[0].clone();
    pres.add_slide(&layout).unwrap();
    pres.add_slide(&layout).unwrap();
    pres.save(&pptx_path).unwrap();
    let pptx_bytes = std::fs::read(&pptx_path).unwrap();
    let _ = std::fs::remove_file(&pptx_path);

    let outs = run_and_download(
        &app,
        "powerpoint.merger",
        &[
            ("files", "a.pptx", pptx_bytes.as_slice()),
            ("files", "b.pptx", pptx_bytes.as_slice()),
        ],
        None,
    )
    .await;
    assert!(outs[0].starts_with(b"PK"));
    verified_count += 1;

    let outs = run_and_download(
        &app,
        "powerpoint.splitter",
        &[("file", "a.pptx", pptx_bytes.as_slice())],
        None,
    )
    .await;
    assert_eq!(outs.len(), 2);
    assert!(outs[0].starts_with(b"PK"));
    verified_count += 1;

    for task_id in [
        "powerpoint.format_converter",
        "powerpoint.slide_image_exporter",
    ] {
        let (status, body) = send(
            app.clone(),
            execute_bytes_request(task_id, &[("file", "a.pptx", pptx_bytes.as_slice())], None),
        )
        .await;
        // Succeeds with 202 if LibreOffice soffice is installed, or returns explicit structured error if missing.
        if status == StatusCode::ACCEPTED {
            assert_eq!(body["data"]["status"], "completed");
        } else {
            assert_eq!(
                body["success"], false,
                "{task_id} unexpected error body: {body}"
            );
        }
        verified_count += 1;
    }

    // --- 7. Archive (4 tasks) ---
    let zip_outs = run_and_download(
        &app,
        "archive.zip_creator",
        &[
            ("files", "one.txt", b"hello".as_slice()),
            ("files", "two.txt", b"world".as_slice()),
        ],
        None,
    )
    .await;
    let zip_bytes = &zip_outs[0];
    assert!(zip_bytes.starts_with(b"PK"));
    verified_count += 1;

    let extracted = run_and_download(
        &app,
        "archive.zip_extractor",
        &[("file", "pack.zip", zip_bytes.as_slice())],
        None,
    )
    .await;
    assert_eq!(extracted.len(), 2);
    verified_count += 1;

    let listed = run_and_download(
        &app,
        "archive.content_listing",
        &[("file", "pack.zip", zip_bytes.as_slice())],
        None,
    )
    .await;
    assert!(String::from_utf8_lossy(&listed[0]).contains("one.txt"));
    verified_count += 1;

    let renamed = run_and_download(
        &app,
        "archive.file_renamer",
        &[("file", "pack.zip", zip_bytes.as_slice())],
        Some(r#"{"renames":{"one.txt":"first.txt"}}"#),
    )
    .await;
    assert!(renamed[0].starts_with(b"PK"));
    verified_count += 1;

    // --- 8. Text (3 tasks) ---
    let merged_txt = run_and_download(
        &app,
        "text.merger",
        &[
            ("files", "a.txt", b"line1".as_slice()),
            ("files", "b.txt", b"line2".as_slice()),
        ],
        Some(r#"{"separator":"\n"}"#),
    )
    .await;
    assert_eq!(String::from_utf8_lossy(&merged_txt[0]), "line1\nline2");
    verified_count += 1;

    let split_txt = run_and_download(
        &app,
        "text.splitter",
        &[("file", "lines.txt", b"one\ntwo\n".as_slice())],
        Some(r#"{"lines_per_file":1}"#),
    )
    .await;
    assert_eq!(split_txt.len(), 2);
    verified_count += 1;

    let html_txt = run_and_download(
        &app,
        "text.format_converter",
        &[("file", "note.txt", b"<ok>".as_slice())],
        Some(r#"{"output_format":"html"}"#),
    )
    .await;
    assert!(String::from_utf8_lossy(&html_txt[0]).contains("&lt;ok&gt;"));
    verified_count += 1;

    assert_eq!(verified_count, 60);
}

#[tokio::test]
async fn configuration_validate_preview_and_process_endpoints_work_end_to_end() {
    let app = app_with_registry(2 * 1024 * 1024);

    // 1. Unknown task configuration -> 404
    let (status, _) = send(
        app.clone(),
        Request::get("/api/tasks/does.not_exist/configuration")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 2. Valid configuration returns rich schema, conditional visibility, and price
    let (status, cfg_body) = send(
        app.clone(),
        Request::get("/api/tasks/image.convert_format/configuration")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(cfg_body["data"]["taskId"], "image.convert_format");
    assert_eq!(cfg_body["data"]["priceInr"], 10);
    let props = cfg_body["data"]["properties"].as_array().unwrap();
    let bg_prop = props.iter().find(|p| p["name"] == "background").unwrap();
    assert_eq!(bg_prop["visibleWhen"]["key"], "format");
    assert_eq!(bg_prop["visibleWhen"]["equals"], "jpg");

    // 3. Upload PNG via /api/files/upload
    let mut png_bytes = Vec::new();
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        6,
        4,
        image::Rgba([20, 100, 200, 255]),
    ))
    .write_to(
        &mut std::io::Cursor::new(&mut png_bytes),
        image::ImageFormat::Png,
    )
    .unwrap();

    let (status, upload_body) =
        send(app.clone(), upload_bytes_request("sample.png", png_bytes)).await;
    assert_eq!(status, StatusCode::CREATED);
    let file_id = upload_body["data"]["file"]["fileId"].as_str().unwrap();

    // 4. Validate invalid properties -> valid: false + fieldErrors
    let (status, val_err) = send(
        app.clone(),
        Request::post("/api/tasks/image.convert_format/validate")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "inputFileIds": [file_id],
                    "properties": { "format": "bmp" }
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(val_err["data"]["valid"], false);
    assert!(val_err["data"]["fieldErrors"]["format"].is_string());

    // 5. Validate valid properties -> valid: true + non-destructive image preview
    let (status, val_ok) = send(
        app.clone(),
        Request::post("/api/tasks/image.convert_format/validate")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "inputFileIds": [file_id],
                    "properties": { "format": "webp" }
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(val_ok["data"]["valid"], true);
    assert_eq!(val_ok["data"]["preview"]["width"], 6);
    assert_eq!(val_ok["data"]["preview"]["height"], 4);

    // 6. Process via POST /api/tasks/{id}/process with custom output filename
    let (status, proc_body) = send(
        app.clone(),
        Request::post("/api/tasks/image.convert_format/process")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "inputFileIds": [file_id],
                    "properties": { "format": "webp" },
                    "output": { "filename": "custom-output" }
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "process failed: {proc_body}");
    assert_eq!(
        proc_body["data"]["outputs"][0]["filename"],
        "custom-output.webp"
    );
    let out_bytes =
        download_bytes(&app, proc_body["data"]["downloadUrls"][0].as_str().unwrap()).await;
    assert!(out_bytes.starts_with(b"RIFF"));
}

#[tokio::test]
async fn inspect_and_preview_endpoints_cover_pdf_image_csv_zip_and_text() {
    let app = app_with_registry(5 * 1024 * 1024);

    // 1. CSV inspection
    let csv_id = upload(&app, "people.csv", "name,city\nAlice,Delhi\nBob,Mumbai\n").await;
    let (status, csv_inspect) = send(
        app.clone(),
        Request::get(format!("/api/files/{csv_id}/inspect"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(csv_inspect["data"]["kind"], "csv");
    assert_eq!(csv_inspect["data"]["totalRows"], 2);
    assert_eq!(csv_inspect["data"]["columns"], json!(["name", "city"]));

    // 2. Text inspection
    let txt_id = upload(&app, "notes.txt", "line one\nline two\nline three\n").await;
    let (status, txt_inspect) = send(
        app.clone(),
        Request::get(format!("/api/files/{txt_id}/inspect"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(txt_inspect["data"]["kind"], "text");
    assert_eq!(txt_inspect["data"]["lineCount"], 3);
    assert_eq!(txt_inspect["data"]["lines"][0]["text"], "line one");

    // 3. ZIP inspection
    let mut zip_buf = Vec::new();
    {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(&mut zip_buf));
        let opts = zip::write::SimpleFileOptions::default();
        w.start_file("a.txt", opts).unwrap();
        std::io::Write::write_all(&mut w, b"hello a").unwrap();
        w.start_file("b.txt", opts).unwrap();
        std::io::Write::write_all(&mut w, b"hello b").unwrap();
        w.finish().unwrap();
    }
    let (_, zip_up) = send(app.clone(), upload_bytes_request("bundle.zip", zip_buf)).await;
    let zip_id = zip_up["data"]["file"]["fileId"].as_str().unwrap();
    let (status, zip_inspect) = send(
        app.clone(),
        Request::get(format!("/api/files/{zip_id}/inspect"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(zip_inspect["data"]["kind"], "archive");
    assert_eq!(zip_inspect["data"]["entryCount"], 2);

    // 4. PDF inspection + PNG page thumbnail + /preview endpoint
    let pdf_bytes = build_test_pdf_bytes(2, false);
    let (_, pdf_up) = send(app.clone(), upload_bytes_request("doc.pdf", pdf_bytes)).await;
    let pdf_id = pdf_up["data"]["file"]["fileId"].as_str().unwrap();
    let (status, pdf_inspect) = send(
        app.clone(),
        Request::get(format!("/api/files/{pdf_id}/inspect"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(pdf_inspect["data"]["kind"], "pdf");
    assert_eq!(pdf_inspect["data"]["pageCount"], 2);
    let thumb_url = pdf_inspect["data"]["pages"][0]["thumbnailUrl"]
        .as_str()
        .unwrap();
    let thumb_bytes = download_bytes(&app, thumb_url).await;
    assert!(thumb_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

    let (status, preview_res) = send(
        app.clone(),
        Request::post("/api/tasks/pdf.split/preview")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "inputFileIds": [pdf_id],
                    "properties": { "mode": "every_page" }
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(preview_res["data"]["valid"], true);
    assert_eq!(preview_res["data"]["preview"]["pageCount"], 2);
}

#[tokio::test]
async fn extended_customisation_properties_modify_real_outputs() {
    let app = app_with_registry(5 * 1024 * 1024);

    // 1. CSV dedup with match_columns + keep: "last" + case_sensitive: false + trim_before_compare: true
    let csv_id = upload(
        &app,
        "dup.csv",
        "email,role\n alice@example.com ,User\nALICE@example.com,Admin\nbob@example.com,User\n",
    )
    .await;
    let (status, dedup_res) = send(
        app.clone(),
        Request::post("/api/tasks/csv.remove_duplicate_rows/process")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "inputFileIds": [csv_id],
                    "properties": {
                        "match_columns": ["email"],
                        "keep": "last",
                        "case_sensitive": false,
                        "trim_before_compare": true,
                        "has_headers": true
                    }
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "dedup failed: {dedup_res}");
    let out_csv = String::from_utf8(
        download_bytes(&app, dedup_res["data"]["downloadUrls"][0].as_str().unwrap()).await,
    )
    .unwrap();
    assert!(out_csv.contains("ALICE@example.com,Admin"));
    assert!(!out_csv.contains("User\nALICE"));
    assert!(out_csv.contains("bob@example.com,User"));

    // 2. Text normalization -> txt output with trim_lines & remove_blank_lines
    let txt_id = upload(&app, "messy.txt", "alpha   \r\n\r\nbeta  \r\n").await;
    let (status, txt_res) = send(
        app.clone(),
        Request::post("/api/tasks/text.format_converter/process")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "inputFileIds": [txt_id],
                    "properties": {
                        "output_format": "txt",
                        "trim_lines": true,
                        "remove_blank_lines": true,
                        "line_endings": "lf"
                    }
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "text failed: {txt_res}");
    let out_txt = String::from_utf8(
        download_bytes(&app, txt_res["data"]["downloadUrls"][0].as_str().unwrap()).await,
    )
    .unwrap();
    assert_eq!(out_txt, "alpha\nbeta");

    // 3. Archive selective extraction
    let mut zip_buf = Vec::new();
    {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(&mut zip_buf));
        let opts = zip::write::SimpleFileOptions::default();
        w.start_file("keep.txt", opts).unwrap();
        std::io::Write::write_all(&mut w, b"keep").unwrap();
        w.start_file("skip.txt", opts).unwrap();
        std::io::Write::write_all(&mut w, b"skip").unwrap();
        w.finish().unwrap();
    }
    let (_, zip_up) = send(app.clone(), upload_bytes_request("sel.zip", zip_buf)).await;
    let zip_id = zip_up["data"]["file"]["fileId"].as_str().unwrap();
    let (status, ext_res) = send(
        app.clone(),
        Request::post("/api/tasks/archive.zip_extractor/process")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "inputFileIds": [zip_id],
                    "properties": { "selected_entries": ["keep.txt"] }
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "extract failed: {ext_res}");
    assert_eq!(ext_res["data"]["outputs"].as_array().unwrap().len(), 1);
    assert_eq!(ext_res["data"]["outputs"][0]["filename"], "keep.txt");
}

#[tokio::test]
async fn workflow_chaining_and_batch_processing_succeed() {
    let app = app_with_registry(5 * 1024 * 1024);

    // 1. Chain: pdf.rotate_pages -> pdf.add_page_numbers
    let pdf_bytes = build_test_pdf_bytes(2, false);
    let (_, pdf_up) = send(app.clone(), upload_bytes_request("chain.pdf", pdf_bytes)).await;
    let pdf_id = pdf_up["data"]["file"]["fileId"].as_str().unwrap();

    let (status, wf_res) = send(
        app.clone(),
        Request::post("/api/workflows/execute")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "inputFileIds": [pdf_id],
                    "steps": [
                        { "taskId": "pdf.rotate_pages", "properties": { "degrees": 90, "apply_to": "odd" } },
                        { "taskId": "pdf.add_page_numbers", "properties": { "start": 10, "prefix": "P", "exclude_first_page": true } }
                    ]
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "workflow failed: {wf_res}");
    let out_pdf = download_bytes(&app, wf_res["data"]["downloadUrls"][0].as_str().unwrap()).await;
    assert!(out_pdf.starts_with(b"%PDF-"));

    // 2. Batch: 2 CSV files with sharedProperties + bundleZip: true
    let c1 = upload(&app, "b1.csv", "col\n  one  \n").await;
    let c2 = upload(&app, "b2.csv", "col\n  two  \n").await;
    let (status, batch_res) = send(
        app.clone(),
        Request::post("/api/tasks/csv.cleaner/batch")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "items": [ { "fileId": c1 }, { "fileId": c2 } ],
                    "sharedProperties": { "text_case": "upper", "has_headers": true },
                    "bundleZip": true
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "batch failed: {batch_res}");
    assert_eq!(batch_res["data"]["succeededCount"], 2);
    assert_eq!(batch_res["data"]["failedCount"], 0);
    let bundle_url = batch_res["data"]["bundleDownloadUrl"].as_str().unwrap();
    let zip_bytes = download_bytes(&app, bundle_url).await;
    assert!(zip_bytes.starts_with(b"PK"));
}

#[tokio::test]
async fn fifteen_page_pdf_interactive_selection_and_export_preserves_order_and_filename() {
    let app = app_with_registry(5 * 1024 * 1024);

    // 1. Upload 15-page PDF
    let pdf_bytes = build_test_pdf_bytes(15, false);
    let (status, up_body) = send(app.clone(), upload_bytes_request("fifteen.pdf", pdf_bytes)).await;
    assert_eq!(status, StatusCode::CREATED);
    let pdf_id = up_body["data"]["file"]["fileId"].as_str().unwrap();

    // 2. Inspect returns 15 pages and thumbnail URLs
    let (status, inspect_body) = send(
        app.clone(),
        Request::get(format!("/api/files/{pdf_id}/inspect"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(inspect_body["data"]["pageCount"], 15);
    assert_eq!(inspect_body["data"]["pages"].as_array().unwrap().len(), 15);

    // 3. Render thumbnail for page 15 at 175% zoom width (~420px)
    let thumb_url = inspect_body["data"]["pages"][14]["thumbnailUrl"]
        .as_str()
        .unwrap();
    let thumb_png = download_bytes(&app, &format!("{thumb_url}?width=420")).await;
    assert!(thumb_png.starts_with(b"\x89PNG\r\n\x1a\n"));

    // 4. Empty selection fails validation
    let (status, empty_val) = send(
        app.clone(),
        Request::post("/api/tasks/pdf.extract_pages/validate")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "inputFileIds": [pdf_id],
                    "properties": { "pages": [] }
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(empty_val["data"]["valid"], false);

    // 5. Extract pages [1, 3, 5] with custom output filename (no extension -> .pdf added)
    let (status, proc_body) = send(
        app.clone(),
        Request::post("/api/tasks/pdf.extract_pages/process")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "inputFileIds": [pdf_id],
                    "properties": { "pages": [1, 3, 5] },
                    "output": { "filename": "selected-pages-1-3-5" }
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "extract failed: {proc_body}");
    assert_eq!(
        proc_body["data"]["outputs"][0]["filename"],
        "selected-pages-1-3-5.pdf"
    );

    // 6. Verify exported PDF has exactly 3 pages and matches pages 1, 3, 5 in original order
    let out_bytes =
        download_bytes(&app, proc_body["data"]["downloadUrls"][0].as_str().unwrap()).await;
    let doc = lopdf::Document::load_mem(&out_bytes).expect("valid exported PDF");
    let pages = doc.get_pages();
    assert_eq!(pages.len(), 3);
    let page_texts: Vec<String> = (1..=3u32)
        .map(|n| doc.extract_text(&[n]).unwrap_or_default())
        .collect();
    assert!(page_texts[0].contains("Page 1"), "got {:?}", page_texts);
    assert!(page_texts[1].contains("Page 3"), "got {:?}", page_texts);
    assert!(page_texts[2].contains("Page 5"), "got {:?}", page_texts);
}

#[tokio::test]
async fn customisation_engine_2_0_parity_and_true_transformation_previews() {
    let app = app_with_registry(5 * 1024 * 1024);

    // 1. Preview capabilities & schema metadata parity
    let (status, cfg) = send(
        app.clone(),
        Request::get("/api/tasks/image.resize/configuration")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        cfg["data"]["previewCapabilities"]["transformationPreview"],
        true
    );
    assert_eq!(cfg["data"]["previewCapabilities"]["outputPreview"], true);

    let (status, compress_cfg) = send(
        app.clone(),
        Request::get("/api/tasks/pdf.compress/configuration")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        compress_cfg["data"]["previewCapabilities"]["transformationPreview"],
        false
    );
    assert_eq!(
        compress_cfg["data"]["previewCapabilities"]["approximatePreview"],
        true
    );

    // 2. Unknown property rejection on /validate and /process
    let csv_id = upload(
        &app,
        "team.csv",
        "email,role\na@x.com,User\na@x.com,Admin\nb@x.com,User\n",
    )
    .await;
    let (status, bad_val) = send(
        app.clone(),
        Request::post("/api/tasks/csv.remove_duplicate_rows/validate")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "inputFileIds": [csv_id],
                    "properties": { "unsupported_flag": true }
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bad_val["data"]["valid"], false);
    assert!(bad_val["data"]["fieldErrors"]["unsupported_flag"].is_string());

    // 3. True transformation preview for CSV deduplication
    let (status, csv_prev) = send(
        app.clone(),
        Request::post("/api/tasks/csv.remove_duplicate_rows/preview")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "inputFileIds": [csv_id],
                    "properties": {
                        "matching_mode": "selected_columns",
                        "match_columns": ["email"],
                        "keep": "last",
                        "has_headers": true
                    }
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(csv_prev["data"]["valid"], true);
    assert_eq!(csv_prev["data"]["preview"]["supported"], true);
    assert_eq!(csv_prev["data"]["preview"]["removedCount"], 1);
    assert_eq!(csv_prev["data"]["preview"]["afterRowCount"], 2);
    assert_eq!(
        csv_prev["data"]["preview"]["previewRows"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // 4. True transformation preview for image.resize
    let mut png_bytes = Vec::new();
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        20,
        12,
        image::Rgba([10, 120, 220, 255]),
    ))
    .write_to(
        &mut std::io::Cursor::new(&mut png_bytes),
        image::ImageFormat::Png,
    )
    .unwrap();
    let (_, img_up) = send(app.clone(), upload_bytes_request("box.png", png_bytes)).await;
    let img_id = img_up["data"]["file"]["fileId"].as_str().unwrap();
    let (status, img_prev) = send(
        app.clone(),
        Request::post("/api/tasks/image.resize/preview")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "inputFileIds": [img_id],
                    "properties": { "width": 10, "height": 6, "fit": "stretch" }
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(img_prev["data"]["preview"]["supported"], true);
    assert_eq!(img_prev["data"]["preview"]["width"], 10);
    assert_eq!(img_prev["data"]["preview"]["height"], 6);
    assert!(img_prev["data"]["preview"]["previewDataUrl"]
        .as_str()
        .unwrap()
        .starts_with("data:image/"));

    // 5. Honest limitation for pdf.compress preview
    let pdf_bytes = build_test_pdf_bytes(3, false);
    let (_, pdf_up) = send(app.clone(), upload_bytes_request("three.pdf", pdf_bytes)).await;
    let pdf_id = pdf_up["data"]["file"]["fileId"].as_str().unwrap();
    let (status, pdf_prev) = send(
        app.clone(),
        Request::post("/api/tasks/pdf.compress/preview")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({ "inputFileIds": [pdf_id], "properties": {} }).to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(pdf_prev["data"]["preview"]["supported"], false);
    assert_eq!(pdf_prev["data"]["preview"]["approximate"], true);
    assert!(pdf_prev["data"]["preview"]["limitationReason"].is_string());
}

#[tokio::test]
async fn pdf_split_preview_matches_actual_output_for_all_modes() {
    let app = app_with_registry(5 * 1024 * 1024);
    let pdf_bytes = build_test_pdf_bytes(5, false);
    let (_, pdf_up) = send(app.clone(), upload_bytes_request("five.pdf", pdf_bytes)).await;
    let pdf_id = pdf_up["data"]["file"]["fileId"].as_str().unwrap();

    // 1. every_page -> 5 output documents
    let (status, every_prev) = send(
        app.clone(),
        Request::post("/api/tasks/pdf.split/preview")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({ "inputFileIds": [pdf_id], "properties": { "mode": "every_page" } })
                    .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(every_prev["data"]["preview"]["outputDocumentCount"], 5);
    assert_eq!(
        every_prev["data"]["preview"]["resultingPageGroups"],
        json!([[1], [2], [3], [4], [5]])
    );

    // 2. ranges -> [2, 4] -> 2 output documents
    let (status, range_prev) = send(
        app.clone(),
        Request::post("/api/tasks/pdf.split/preview")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({ "inputFileIds": [pdf_id], "properties": { "mode": "ranges", "pages": [2, 4] } })
                    .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(range_prev["data"]["preview"]["outputDocumentCount"], 2);
    assert_eq!(
        range_prev["data"]["preview"]["resultingPageGroups"],
        json!([[2], [4]])
    );

    // 3. fixed_count (2 pages per output on 5 pages -> 3 groups: [1,2], [3,4], [5])
    let (status, fixed_prev) = send(
        app.clone(),
        Request::post("/api/tasks/pdf.split/preview")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({ "inputFileIds": [pdf_id], "properties": { "mode": "fixed_count", "pages_per_output": 2 } })
                    .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(fixed_prev["data"]["preview"]["outputDocumentCount"], 3);
    assert_eq!(
        fixed_prev["data"]["preview"]["resultingPageGroups"],
        json!([[1, 2], [3, 4], [5]])
    );
    assert!(!fixed_prev["data"]["preview"]["groupThumbnails"]
        .as_array()
        .unwrap()
        .is_empty());

    // Actual /process output count matches preview (3 PDFs)
    let (status, proc_res) = send(
        app.clone(),
        Request::post("/api/tasks/pdf.split/process")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({ "inputFileIds": [pdf_id], "properties": { "mode": "fixed_count", "pages_per_output": 2 } })
                    .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(proc_res["data"]["outputs"].as_array().unwrap().len(), 3);

    // 4. Out-of-range page in ranges mode -> supported: false
    let (status, bad_prev) = send(
        app.clone(),
        Request::post("/api/tasks/pdf.split/preview")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({ "inputFileIds": [pdf_id], "properties": { "mode": "ranges", "pages": [99] } })
                    .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bad_prev["data"]["preview"]["supported"], false);
    assert!(bad_prev["data"]["preview"]["limitationReason"].is_string());
}

#[tokio::test]
async fn archive_preview_and_multi_instance_shared_storage_work() {
    let shared_root = std::env::temp_dir().join(format!(
        "filework-shared-test-{:032x}",
        rand::random::<u128>()
    ));
    let make_instance = |root: std::path::PathBuf| {
        let concurrency = std::sync::Arc::new(tokio::sync::Semaphore::new(2));
        let mut registry = filework_backend::registry::TaskRegistry::new();
        filework_backend::engines::register_processors_with_spreadsheet_semaphore(
            &mut registry,
            5 * 1024 * 1024,
            std::sync::Arc::clone(&concurrency),
        )
        .unwrap();
        let cfg = filework_backend::config::AppConfig {
            bind_addr: "127.0.0.1:3000".parse().unwrap(),
            max_file_size_bytes: 5 * 1024 * 1024,
            allowed_origin: None,
            dev_allowed_origin: None,
            max_concurrent_tasks: 2,
            task_timeout_seconds: 60,
            spreadsheet_concurrency: 2,
            storage_root: Some(root),
            artifact_ttl_seconds: 1800,
            cleanup_interval_seconds: 60,
            blob_token: None,
            blob_api_base: None,
            cron_secret: None,
        };
        let state =
            filework_backend::http::AppState::new(cfg, std::sync::Arc::new(registry), concurrency)
                .unwrap();
        filework_backend::http::router(state)
    };

    let instance_a = make_instance(shared_root.clone());
    let instance_b = make_instance(shared_root.clone());

    // Upload ZIP on instance A
    let mut zip_buf = Vec::new();
    {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(&mut zip_buf));
        let opts = zip::write::SimpleFileOptions::default();
        w.start_file("one.txt", opts).unwrap();
        std::io::Write::write_all(&mut w, b"hello 1").unwrap();
        w.start_file("two.txt", opts).unwrap();
        std::io::Write::write_all(&mut w, b"hello 2").unwrap();
        w.finish().unwrap();
    }
    let (status, up) = send(
        instance_a.clone(),
        upload_bytes_request("shared.zip", zip_buf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let file_id = up["data"]["file"]["fileId"].as_str().unwrap();

    // Preview on instance B (different backend instance sharing storage_root)
    let (status, prev) = send(
        instance_b.clone(),
        Request::post("/api/tasks/archive.zip_extractor/preview")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "inputFileIds": [file_id],
                    "properties": { "selected_entries": ["one.txt"] }
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(prev["data"]["preview"]["supported"], true);
    assert_eq!(prev["data"]["preview"]["entryCount"], 1);

    // Process on instance B, download result on instance A
    let (status, proc_res) = send(
        instance_b,
        Request::post("/api/tasks/archive.zip_extractor/process")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "inputFileIds": [file_id],
                    "properties": { "selected_entries": ["one.txt"] }
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let dl_bytes = download_bytes(
        &instance_a,
        proc_res["data"]["downloadUrls"][0].as_str().unwrap(),
    )
    .await;
    assert_eq!(dl_bytes, b"hello 1");

    let _ = std::fs::remove_dir_all(&shared_root);
}

#[tokio::test]
async fn cors_supports_production_and_dev_origins_and_rejects_unknown() {
    let mut cfg = config(1024 * 1024);
    cfg.allowed_origin = Some("https://fileflow.vercel.app".to_owned());
    cfg.dev_allowed_origin = Some("http://127.0.0.1:5500".to_owned());
    let app = http::router(
        AppState::new(
            cfg,
            Arc::new(TaskRegistry::new()),
            Arc::new(Semaphore::new(1)),
        )
        .unwrap(),
    );

    // 1. Production origin preflight succeeds
    let prod_opt = app
        .clone()
        .oneshot(
            Request::builder()
                .method("OPTIONS")
                .uri("/api/tasks")
                .header("origin", "https://fileflow.vercel.app")
                .header("access-control-request-method", "POST")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(prod_opt.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        prod_opt.headers()["access-control-allow-origin"],
        "https://fileflow.vercel.app"
    );

    // 2. Separate dev origin preflight succeeds
    let dev_opt = app
        .clone()
        .oneshot(
            Request::builder()
                .method("OPTIONS")
                .uri("/api/files/upload")
                .header("origin", "http://127.0.0.1:5500")
                .header("access-control-request-method", "POST")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dev_opt.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        dev_opt.headers()["access-control-allow-origin"],
        "http://127.0.0.1:5500"
    );

    // 3. Unknown origin gets no Access-Control-Allow-Origin
    let evil_res = app
        .clone()
        .oneshot(
            Request::get("/health")
                .header("origin", "https://evil.example.com")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(evil_res.status(), StatusCode::OK);
    assert!(evil_res
        .headers()
        .get("access-control-allow-origin")
        .is_none());

    // 4. Actual GET includes Access-Control-Allow-Origin + Vary
    let ok_res = app
        .oneshot(
            Request::get("/health")
                .header("origin", "https://fileflow.vercel.app")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_res.status(), StatusCode::OK);
    assert_eq!(
        ok_res.headers()["access-control-allow-origin"],
        "https://fileflow.vercel.app"
    );
    assert_eq!(ok_res.headers()["vary"], "Origin");
}

async fn spawn_mock_blob_server() -> (
    String,
    Arc<tokio::sync::RwLock<std::collections::HashMap<String, Vec<u8>>>>,
) {
    use axum::{
        body::Bytes,
        extract::{Path as AxumPath, Query as AxumQuery, State as AxumState},
        routing::{get, post, put},
        Json,
    };
    use std::collections::HashMap;
    use tokio::sync::RwLock;

    #[derive(Clone)]
    struct MockBlobState {
        base_url: String,
        items: Arc<RwLock<HashMap<String, Vec<u8>>>>,
    }

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");
    let items = Arc::new(RwLock::new(HashMap::new()));
    let state = MockBlobState {
        base_url: base_url.clone(),
        items: Arc::clone(&items),
    };

    #[derive(serde::Deserialize)]
    struct ListQ {
        prefix: Option<String>,
    }

    #[derive(serde::Deserialize)]
    struct DeleteBody {
        urls: Vec<String>,
    }

    async fn list_blobs(
        AxumState(st): AxumState<MockBlobState>,
        AxumQuery(q): AxumQuery<ListQ>,
    ) -> Json<Value> {
        let prefix = q.prefix.unwrap_or_default();
        let guard = st.items.read().await;
        let blobs = guard
            .iter()
            .filter(|(k, _)| k.starts_with(&prefix))
            .map(|(k, v)| {
                json!({
                    "url": format!("{}/blob/{k}", st.base_url),
                    "pathname": k,
                    "size": v.len(),
                })
            })
            .collect::<Vec<_>>();
        Json(json!({ "blobs": blobs }))
    }

    async fn put_blob(
        AxumState(st): AxumState<MockBlobState>,
        AxumPath(pathname): AxumPath<String>,
        body: Bytes,
    ) -> Json<Value> {
        st.items
            .write()
            .await
            .insert(pathname.clone(), body.to_vec());
        Json(json!({
            "url": format!("{}/blob/{pathname}", st.base_url),
            "pathname": pathname,
            "contentType": "application/octet-stream",
        }))
    }

    async fn get_blob(
        AxumState(st): AxumState<MockBlobState>,
        AxumPath(pathname): AxumPath<String>,
    ) -> Result<Vec<u8>, StatusCode> {
        st.items
            .read()
            .await
            .get(&pathname)
            .cloned()
            .ok_or(StatusCode::NOT_FOUND)
    }

    async fn delete_blobs(
        AxumState(st): AxumState<MockBlobState>,
        Json(body): Json<DeleteBody>,
    ) -> Json<Value> {
        let mut guard = st.items.write().await;
        let prefix = format!("{}/blob/", st.base_url);
        for url in body.urls {
            if let Some(key) = url.strip_prefix(&prefix) {
                guard.remove(key);
            }
        }
        Json(json!({}))
    }

    let router = Router::new()
        .route("/", get(list_blobs))
        .route("/delete", post(delete_blobs))
        .route("/blob/{*pathname}", get(get_blob))
        .route("/{*pathname}", put(put_blob))
        .with_state(state);

    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    (base_url, items)
}

#[tokio::test]
async fn vercel_blob_persists_across_cold_instance_restarts() {
    let (blob_base, blob_items) = spawn_mock_blob_server().await;

    let mut cfg_a = config(1024 * 1024);
    cfg_a.blob_token = Some("vercel_blob_rw_test_token".to_owned());
    cfg_a.blob_api_base = Some(blob_base.clone());
    let mut reg_a = TaskRegistry::new();
    engines::register_processors(&mut reg_a, 1024 * 1024).unwrap();
    let instance_a =
        http::router(AppState::new(cfg_a, Arc::new(reg_a), Arc::new(Semaphore::new(2))).unwrap());

    // Instance B has completely separate empty /tmp storage, sharing ONLY Blob
    let mut cfg_b = config(1024 * 1024);
    cfg_b.blob_token = Some("vercel_blob_rw_test_token".to_owned());
    cfg_b.blob_api_base = Some(blob_base);
    let mut reg_b = TaskRegistry::new();
    engines::register_processors(&mut reg_b, 1024 * 1024).unwrap();
    let instance_b =
        http::router(AppState::new(cfg_b, Arc::new(reg_b), Arc::new(Semaphore::new(2))).unwrap());

    // 1. Upload on instance A
    let (status, upload_json) = send(
        instance_a.clone(),
        upload_request("notes.txt", "hello  world \n"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let file_id = upload_json["data"]["file"]["fileId"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(blob_items
        .read()
        .await
        .contains_key(&format!("meta/file-{file_id}.json")));

    // 2. Inspect & process on fresh instance B (must hydrate from Blob!)
    let (inspect_status, inspect_json) = send(
        instance_b.clone(),
        Request::get(format!("/api/files/{file_id}/inspect"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(inspect_status, StatusCode::OK);
    assert_eq!(inspect_json["data"]["fileName"], "notes.txt");

    let (proc_status, proc_json) = send(
        instance_b.clone(),
        Request::post("/api/tasks/text.format_converter/process")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "inputFileIds": [file_id],
                    "properties": { "output_format": "html" }
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(proc_status, StatusCode::ACCEPTED);
    let dl_url = proc_json["data"]["downloadUrls"][0].as_str().unwrap();

    // 3. Download result back on instance A (must hydrate result from Blob!)
    let dl_bytes = download_bytes(&instance_a, dl_url).await;
    let dl_text = String::from_utf8_lossy(&dl_bytes);
    assert!(dl_text.contains("hello") && dl_text.contains("world"));
}

#[tokio::test]
async fn session_ownership_blocks_cross_user_access() {
    let app = app(1024 * 1024);
    let mut req = upload_request("secret.txt", "private user data");
    req.headers_mut()
        .insert("x-fileflow-session", "session-user-alpha".parse().unwrap());
    let (status, upload_json) = send(app.clone(), req).await;
    assert_eq!(status, StatusCode::CREATED);
    let file_id = upload_json["data"]["file"]["fileId"]
        .as_str()
        .unwrap()
        .to_owned();

    // User Beta cannot inspect User Alpha's file
    let (beta_status, _) = send(
        app.clone(),
        Request::get(format!("/api/files/{file_id}/inspect"))
            .header("x-fileflow-session", "session-user-beta")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(beta_status, StatusCode::FORBIDDEN);

    // User Alpha can inspect it
    let (alpha_status, _) = send(
        app.clone(),
        Request::get(format!("/api/files/{file_id}/inspect"))
            .header("x-fileflow-session", "session-user-alpha")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(alpha_status, StatusCode::OK);
}

#[tokio::test]
async fn cron_cleanup_requires_secret_and_deletes_expired_blobs() {
    let (blob_base, blob_items) = spawn_mock_blob_server().await;
    let mut cfg = config(1024 * 1024);
    cfg.blob_token = Some("vercel_blob_rw_test_token".to_owned());
    cfg.blob_api_base = Some(blob_base.clone());
    cfg.cron_secret = Some("super-secret-cron-key".to_owned());
    let app = http::router(
        AppState::new(
            cfg,
            Arc::new(TaskRegistry::new()),
            Arc::new(Semaphore::new(1)),
        )
        .unwrap(),
    );

    // 1. Missing or wrong secret -> 401
    let (unauth_status, _) = send(
        app.clone(),
        Request::get("/api/cron/cleanup")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(unauth_status, StatusCode::UNAUTHORIZED);

    // Seed an already-expired metadata + blob directly in mock Blob store
    let expired_id = "deadbeef00000000deadbeef00000000";
    let expired_path = format!("uploads/{expired_id}.txt");
    let expired_meta = serde_json::to_vec(&json!({
        "id": expired_id,
        "path": "expired.txt",
        "file_name": "expired.txt",
        "extension": "txt",
        "content_type": "text/plain",
        "size_bytes": 3,
        "created_at_unix": 1,
        "expires_at_unix": 1,
        "owner_id": null,
        "blob_url": format!("{blob_base}/blob/{expired_path}"),
        "blob_pathname": expired_path,
    }))
    .unwrap();
    {
        let mut guard = blob_items.write().await;
        guard.insert(expired_path, b"old".to_vec());
        guard.insert(format!("meta/file-{expired_id}.json"), expired_meta);
    }

    // 2. Authorized request -> 200 and deletes expired Blob + metadata
    let (ok_status, ok_json) = send(
        app.clone(),
        Request::get("/api/cron/cleanup")
            .header("authorization", "Bearer super-secret-cron-key")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(ok_status, StatusCode::OK);
    assert!(ok_json["success"].as_bool().unwrap());
    assert_eq!(ok_json["data"]["removedFiles"], 1);
    assert!(blob_items.read().await.is_empty());
}

#[tokio::test]
async fn upload_authorize_validates_name_and_size() {
    let app = app(1024);
    let (ok_status, ok_json) = send(
        app.clone(),
        Request::post("/api/files/upload-authorize")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({ "fileName": "report.pdf", "sizeBytes": 512 }).to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(ok_status, StatusCode::OK);
    assert!(ok_json["data"]["pathname"]
        .as_str()
        .unwrap()
        .ends_with(".pdf"));

    let (too_big_status, _) = send(
        app.clone(),
        Request::post("/api/files/upload-authorize")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({ "fileName": "report.pdf", "sizeBytes": 2048 }).to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(too_big_status, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn direct_upload_blocks_untrusted_urls_unauthorized_tokens_and_cleans_invalid_blobs() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use tokio::net::TcpListener;

    // Spin up an attacker server to verify BLOB_READ_WRITE_TOKEN is NEVER sent to it
    let attacker_hit = Arc::new(AtomicBool::new(false));
    let attacker_hit_clone = Arc::clone(&attacker_hit);
    let attacker_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let attacker_addr = attacker_listener.local_addr().unwrap();
    let attacker_app = Router::new().fallback(move || {
        let flag = Arc::clone(&attacker_hit_clone);
        async move {
            flag.store(true, Ordering::SeqCst);
            StatusCode::OK
        }
    });
    tokio::spawn(async move {
        let _ = axum::serve(attacker_listener, attacker_app).await;
    });

    let (blob_base, blob_items) = spawn_mock_blob_server().await;
    let mut cfg_a = config(1024 * 1024);
    cfg_a.blob_token = Some("vercel_blob_rw_secret_token".to_owned());
    cfg_a.blob_api_base = Some(blob_base.clone());
    let mut reg_a = TaskRegistry::new();
    engines::register_processors(&mut reg_a, 1024 * 1024).unwrap();
    let instance_a =
        http::router(AppState::new(cfg_a, Arc::new(reg_a), Arc::new(Semaphore::new(2))).unwrap());

    let mut cfg_b = config(1024 * 1024);
    cfg_b.blob_token = Some("vercel_blob_rw_secret_token".to_owned());
    cfg_b.blob_api_base = Some(blob_base);
    let mut reg_b = TaskRegistry::new();
    engines::register_processors(&mut reg_b, 1024 * 1024).unwrap();
    let instance_b =
        http::router(AppState::new(cfg_b, Arc::new(reg_b), Arc::new(Semaphore::new(2))).unwrap());

    // 1. Authorize upload as session-user-alpha
    let (auth_status, auth_json) = send(
        instance_a.clone(),
        Request::post("/api/files/upload-authorize")
            .header("content-type", "application/json")
            .header("x-fileflow-session", "session-user-alpha")
            .body(Body::from(
                json!({ "fileName": "clean.txt", "sizeBytes": 12 }).to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(auth_status, StatusCode::OK);
    let file_id = auth_json["data"]["fileId"].as_str().unwrap().to_owned();
    let auth_token = auth_json["data"]["authorizationToken"]
        .as_str()
        .unwrap()
        .to_owned();
    let pathname = auth_json["data"]["pathname"].as_str().unwrap().to_owned();

    // Seed valid uploaded bytes in mock Blob store
    blob_items
        .write()
        .await
        .insert(pathname.clone(), b"hello world\n".to_vec());

    // 2. Malicious blobUrl to attacker host is rejected and NEVER contacts attacker
    let (evil_status, _) = send(
        instance_b.clone(),
        Request::post("/api/files/upload-complete")
            .header("content-type", "application/json")
            .header("x-fileflow-session", "session-user-alpha")
            .body(Body::from(
                json!({
                    "fileId": file_id,
                    "authorizationToken": auth_token,
                    "blobUrl": format!("http://{attacker_addr}/uploads/{file_id}.txt")
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(evil_status, StatusCode::FORBIDDEN);
    assert!(!attacker_hit.load(Ordering::SeqCst));

    // Re-authorize because single-use token was consumed above
    let (auth_status2, auth_json2) = send(
        instance_a.clone(),
        Request::post("/api/files/upload-authorize")
            .header("content-type", "application/json")
            .header("x-fileflow-session", "session-user-alpha")
            .body(Body::from(
                json!({ "fileName": "clean.txt", "sizeBytes": 12 }).to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(auth_status2, StatusCode::OK);
    let file_id2 = auth_json2["data"]["fileId"].as_str().unwrap().to_owned();
    let auth_token2 = auth_json2["data"]["authorizationToken"]
        .as_str()
        .unwrap()
        .to_owned();
    let pathname2 = auth_json2["data"]["pathname"].as_str().unwrap().to_owned();
    blob_items
        .write()
        .await
        .insert(pathname2.clone(), b"hello world\n".to_vec());

    // 3. Complete upload on cold instance B without passing any blobUrl at all!
    let (ok_status, ok_json) = send(
        instance_b.clone(),
        Request::post("/api/files/upload-complete")
            .header("content-type", "application/json")
            .header("x-fileflow-session", "session-user-alpha")
            .body(Body::from(
                json!({
                    "fileId": file_id2,
                    "authorizationToken": auth_token2
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(ok_status, StatusCode::CREATED);
    assert_eq!(ok_json["data"]["file"]["fileId"], file_id2);

    // 4. Delete from instance A and verify cold instance B returns 404
    let (del_status, _) = send(
        instance_a.clone(),
        Request::delete(format!("/api/files/{file_id2}"))
            .header("x-fileflow-session", "session-user-alpha")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(del_status, StatusCode::OK);
    let (after_del_status, _) = send(
        instance_b.clone(),
        Request::get(format!("/api/files/{file_id2}"))
            .header("x-fileflow-session", "session-user-alpha")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(after_del_status, StatusCode::NOT_FOUND);

    // 5. Failed upload validation (binary disguised as .txt) deletes orphaned Blob
    let (_, bad_auth) = send(
        instance_a.clone(),
        Request::post("/api/files/upload-authorize")
            .header("content-type", "application/json")
            .header("x-fileflow-session", "session-user-alpha")
            .body(Body::from(
                json!({ "fileName": "bad.txt", "sizeBytes": 16 }).to_string(),
            ))
            .unwrap(),
    )
    .await;
    let bad_id = bad_auth["data"]["fileId"].as_str().unwrap().to_owned();
    let bad_token = bad_auth["data"]["authorizationToken"]
        .as_str()
        .unwrap()
        .to_owned();
    let bad_path = bad_auth["data"]["pathname"].as_str().unwrap().to_owned();
    blob_items
        .write()
        .await
        .insert(bad_path.clone(), vec![0x00, 0xFF, 0x00, 0xFE, 0x01, 0x02]);
    let (bad_status, _) = send(
        instance_b,
        Request::post("/api/files/upload-complete")
            .header("content-type", "application/json")
            .header("x-fileflow-session", "session-user-alpha")
            .body(Body::from(
                json!({
                    "fileId": bad_id,
                    "authorizationToken": bad_token
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(bad_status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(!blob_items.read().await.contains_key(&bad_path));
}


#[tokio::test]
async fn invalid_upload_authorization_attempt_does_not_consume_valid_token() {
    let state = AppState::with_limits(1024 * 1024, Arc::new(Semaphore::new(2))).unwrap();
    let (file_id, _) = state.files.new_file_id_and_path("txt").unwrap();
    let auth = state
        .files
        .create_upload_authorization_async(
            file_id.clone(),
            "notes.txt".to_owned(),
            "txt".to_owned(),
            1024 * 1024,
            Some("session-user-alpha".to_owned()),
        )
        .await
        .unwrap();

    let invalid = state
        .files
        .consume_upload_authorization_async(
            &file_id,
            "incorrect-token",
            Some("session-user-alpha"),
        )
        .await;
    assert!(invalid.is_err());

    let consumed = state
        .files
        .consume_upload_authorization_async(
            &file_id,
            &auth.auth_token,
            Some("session-user-alpha"),
        )
        .await
        .expect("the valid token must remain usable after an invalid attempt");
    assert_eq!(consumed.file_id, file_id);

    let replay = state
        .files
        .consume_upload_authorization_async(
            &file_id,
            &auth.auth_token,
            Some("session-user-alpha"),
        )
        .await;
    assert!(replay.is_err(), "a consumed token must not be reusable");
}
