mod db;
mod grpc;
mod hid;

use std::sync::Arc;
use tonic::transport::Server;

use db::DbManager;
use grpc::proto::driver_grpc_server::DriverGrpcServer;
use grpc::DriverService;
use hid::HidManager;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let addr = "127.0.0.1:3814".parse()?;
    let hid = Arc::new(HidManager::new()?);
    let db = Arc::new(DbManager::new());

    let service = DriverService { hid, db };
    let grpc_service = tonic_web::enable(DriverGrpcServer::new(service));

    println!("iot_driver (Linux) listening on http://{addr}");

    Server::builder()
        .accept_http1(true)
        .add_service(grpc_service)
        .serve(addr)
        .await?;

    Ok(())
}
