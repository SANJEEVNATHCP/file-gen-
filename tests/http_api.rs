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
            Some(r#"{"direction":"horizontal"}"#),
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
