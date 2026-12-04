use actix_web::{App, HttpResponse, HttpServer, get, web};
use actix_web_prom::PrometheusMetricsBuilder;
use std::fs::remove_file;
use std::io::{Error, ErrorKind};
use std::sync::Arc;

use crate::AppState;

/// One route group. Closures have unique types, so callers box them.
pub type Configure = Arc<dyn Fn(&mut web::ServiceConfig) + Send + Sync>;

#[get("/healthz")]
async fn health() -> HttpResponse {
    HttpResponse::Ok().body("ok")
}

#[actix_web::main]
pub async fn serve(path: String, configures: Vec<Configure>) -> Result<(), Error> {
    let _ = remove_file(&path);

    let prometheus = PrometheusMetricsBuilder::new("api")
        .endpoint("/metrics")
        .build()
        .map_err(|error| {
            Error::new(
                ErrorKind::BrokenPipe,
                format!("build prometheus metric failed: {error}"),
            )
        })?;
    let data = AppState::new().await?;

    // Factory chạy lại cho mỗi worker, nên configures phải clone được.
    HttpServer::new(move || {
        let mut app = App::new()
            .app_data(web::Data::new(data.clone()))
            .wrap(prometheus.clone())
            .service(health);

        for configure in &configures {
            let configure = configure.clone();
            app = app.configure(move |cfg| configure(cfg));
        }

        app
    })
    .bind_uds(path)?
    .run()
    .await
}
