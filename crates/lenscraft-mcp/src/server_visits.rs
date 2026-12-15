//! HTTP API routes for the shared Visit Board (`visits.json`).
//!
//! Uses `lenscraft_core::board::VisitBoard` directly so the iPhone PWA,
//! desktop `lenscraft-app`, CLI, and MCP tools all read and write the
//! same validated JSON file atomically.
use axum::extract::Path as AxumPath;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch};
use axum::{Json, Router};
use lenscraft_core::board::{default_board_path, NewVisit, VisitBoard, BOARD_COLUMNS};
use lenscraft_core::LensError;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;

fn err_resp(e: &LensError) -> Response {
    let status = match e {
        LensError::InvalidInput(_) => StatusCode::BAD_REQUEST,
        LensError::Offline(_) => StatusCode::BAD_GATEWAY,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (
        status,
        Json(json!({"error": e.to_string(), "kind": e.kind()})),
    )
        .into_response()
}

fn board_payload(board: &VisitBoard) -> Value {
    let cols: Vec<Value> = BOARD_COLUMNS
        .iter()
        .map(|(id, title)| json!({"id": id, "title": title}))
        .collect();
    json!({
        "version": board.version,
        "columns": cols,
        "cards": board.cards,
    })
}

fn default_seen_column() -> String {
    "seen".to_string()
}

#[derive(Deserialize)]
pub(crate) struct AddVisitReq {
    #[serde(default = "default_seen_column")]
    pub column: String,
    pub title: String,
    #[serde(default)]
    pub creator: String,
    #[serde(default)]
    pub museum: String,
    #[serde(default)]
    pub qid: Option<String>,
    #[serde(default)]
    pub note: String,
}

#[derive(Deserialize)]
pub(crate) struct PatchVisitReq {
    #[serde(default)]
    pub column: Option<String>,
    #[serde(default)]
    pub index: Option<usize>,
    #[serde(default)]
    pub note: Option<String>,
}

fn load_board_json(path: &Path) -> Result<Value, LensError> {
    let board = VisitBoard::load(path)?;
    Ok(board_payload(&board))
}

fn add_visit_at(path: &Path, req: &AddVisitReq) -> Result<Value, LensError> {
    let mut board = VisitBoard::load(path)?;
    let card = board.add(&NewVisit {
        column: &req.column,
        title: &req.title,
        creator: &req.creator,
        museum: &req.museum,
        qid: req.qid.as_deref(),
        note: &req.note,
    })?;
    board.save(path)?;
    Ok(json!({
        "card": card,
        "board": board_payload(&board),
    }))
}

fn patch_visit_at(path: &Path, id: &str, req: &PatchVisitReq) -> Result<Value, LensError> {
    let mut board = VisitBoard::load(path)?;
    if let Some(col) = req.column.as_deref() {
        board.move_card(id, col, req.index)?;
    }
    if let Some(note) = req.note.as_deref() {
        board.set_note(id, note)?;
    }
    board.save(path)?;
    Ok(json!({ "board": board_payload(&board) }))
}

fn delete_visit_at(path: &Path, id: &str) -> Result<Value, LensError> {
    let mut board = VisitBoard::load(path)?;
    let removed = board.remove(id)?;
    board.save(path)?;
    Ok(json!({
        "removed": removed,
        "board": board_payload(&board),
    }))
}

async fn api_visits_list() -> Response {
    let res = tokio::task::spawn_blocking(move || load_board_json(&default_board_path())).await;
    match res {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(e)) => err_resp(&e),
        Err(e) => err_resp(&LensError::Protocol(e.to_string())),
    }
}

async fn api_visits_add(Json(req): Json<AddVisitReq>) -> Response {
    let res = tokio::task::spawn_blocking(move || add_visit_at(&default_board_path(), &req)).await;
    match res {
        Ok(Ok(v)) => (StatusCode::CREATED, Json(v)).into_response(),
        Ok(Err(e)) => err_resp(&e),
        Err(e) => err_resp(&LensError::Protocol(e.to_string())),
    }
}

async fn api_visits_patch(
    AxumPath(id): AxumPath<String>,
    Json(req): Json<PatchVisitReq>,
) -> Response {
    let res =
        tokio::task::spawn_blocking(move || patch_visit_at(&default_board_path(), &id, &req)).await;
    match res {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(e)) => err_resp(&e),
        Err(e) => err_resp(&LensError::Protocol(e.to_string())),
    }
}

async fn api_visits_delete(AxumPath(id): AxumPath<String>) -> Response {
    let res =
        tokio::task::spawn_blocking(move || delete_visit_at(&default_board_path(), &id)).await;
    match res {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(e)) => err_resp(&e),
        Err(e) => err_resp(&LensError::Protocol(e.to_string())),
    }
}

pub fn routes() -> Router {
    Router::new()
        .route("/api/visits", get(api_visits_list).post(api_visits_add))
        .route(
            "/api/visits/{id}",
            patch(api_visits_patch).delete(api_visits_delete),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_board(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "lens-server-visits-{tag}-{}.json",
            std::process::id()
        ))
    }

    #[test]
    fn visits_http_helpers_roundtrip_add_patch_delete() -> Result<(), LensError> {
        let path = temp_board("rt");
        let _ = std::fs::remove_file(&path);

        let initial = load_board_json(&path)?;
        assert_eq!(initial["cards"].as_array().map(Vec::len), Some(0));
        assert_eq!(initial["columns"].as_array().map(Vec::len), Some(4));

        let added = add_visit_at(
            &path,
            &AddVisitReq {
                column: "seen".into(),
                title: "The Hunters in the Snow".into(),
                creator: "Pieter Bruegel the Elder".into(),
                museum: "Kunsthistorisches Museum".into(),
                qid: Some("Q500985".into()),
                note: "Gallery X".into(),
            },
        )?;
        let id = added["card"]["id"].as_str().unwrap_or_default().to_string();
        assert!(!id.is_empty());

        let patched = patch_visit_at(
            &path,
            &id,
            &PatchVisitReq {
                column: Some("favourite".into()),
                index: None,
                note: Some("Gallery X - stunning light".into()),
            },
        )?;
        assert_eq!(patched["board"]["cards"][0]["column"], "favourite");
        assert_eq!(
            patched["board"]["cards"][0]["note"],
            "Gallery X - stunning light"
        );

        let deleted = delete_visit_at(&path, &id)?;
        assert_eq!(deleted["removed"]["id"], id);
        assert_eq!(deleted["board"]["cards"].as_array().map(Vec::len), Some(0));

        let _ = std::fs::remove_file(&path);
        Ok(())
    }
}
