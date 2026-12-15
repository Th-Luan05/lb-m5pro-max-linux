use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tokio_stream::Stream;
use tonic::{Request, Response, Status};

use crate::db::DbManager;
use crate::hid::{DiscoveredDevice, HidManager};

pub mod proto {
    tonic::include_proto!("driver");
}

use proto::driver_grpc_server::DriverGrpc;
use proto::*;

pub struct DriverService {
    pub hid: Arc<HidManager>,
    pub db: Arc<DbManager>,
}

fn to_dj_dev(d: &DiscoveredDevice) -> DjDev {
    if d.is_dongle_common {
        DjDev {
            dev: None,
            dangle_common_dev: Some(DangleCommon {
                keyboard: None,
                mouse: Some(DangleStatus {
                    status_oneof: Some(dangle_status::StatusOneof::Status(Status24 {
                        battery: d.battery,
                        is_online: d.is_online,
                    })),
                }),
                path: d.path.clone(),
                keyboard_id: 0,
                mouse_id: d.mouse_id,
                vid: d.vid as u32,
                pid: d.pid as u32,
            }),
        }
    } else {
        DjDev {
            dev: Some(Device {
                dev_type: DeviceType::Yzwkeyboard as i32,
                is24: false,
                path: d.path.clone(),
                id: d.dev_id,
                battery: d.battery,
                is_online: d.is_online,
                vid: d.vid as u32,
                pid: d.pid as u32,
            }),
            dangle_common_dev: None,
        }
    }
}

type BoxStream<T> = Pin<Box<dyn Stream<Item = Result<T, Status>> + Send>>;

#[tonic::async_trait]
impl DriverGrpc for DriverService {
    type watchDevListStream = BoxStream<DeviceList>;
    type watchVenderStream = BoxStream<VenderMsg>;
    type watchSystemInfoStream = BoxStream<SystemInfo>;
    type upgradeOTAGATTStream = BoxStream<Progress>;

    async fn watch_dev_list(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<Self::watchDevListStream>, Status> {
        let hid = Arc::clone(&self.hid);
        let stream = async_stream::try_stream! {
            let mut prev = tokio::task::spawn_blocking({
                let hid = Arc::clone(&hid);
                move || hid.scan_devices()
            })
            .await
            .unwrap_or_default();
            println!("[watchDevList] init: {:?}", prev);
            yield DeviceList {
                dev_list: prev.iter().map(to_dj_dev).collect(),
                r#type: DeviceListChangeType::Init as i32,
            };

            let mut interval = tokio::time::interval(Duration::from_secs(2));
            loop {
                interval.tick().await;
                let curr = tokio::task::spawn_blocking({
                    let hid = Arc::clone(&hid);
                    move || hid.scan_devices()
                })
                .await
                .unwrap_or_default();
                if curr != prev {
                    println!("[watchDevList] change: {:?}", curr);
                    prev = curr.clone();
                    yield DeviceList {
                        dev_list: curr.iter().map(to_dj_dev).collect(),
                        r#type: DeviceListChangeType::Change as i32,
                    };
                }
            }
        };
        Ok(Response::new(Box::pin(stream)))
    }

    async fn watch_vender(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<Self::watchVenderStream>, Status> {
        let stream = tokio_stream::pending();
        Ok(Response::new(Box::pin(stream)))
    }

    async fn watch_system_info(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<Self::watchSystemInfoStream>, Status> {
        let stream = tokio_stream::pending();
        Ok(Response::new(Box::pin(stream)))
    }

    async fn send_msg(&self, request: Request<SendMsg>) -> Result<Response<ResSend>, Status> {
        let req = request.into_inner();
        let hid = Arc::clone(&self.hid);
        let res = tokio::task::spawn_blocking(move || {
            hid.send_feature(
                &req.device_path,
                &req.msg,
                req.check_sum_type,
                req.dangle_dev_type,
            )
        })
        .await
        .map_err(|e| Status::internal(format!("task join error: {e}")))?;
        let err = match res {
            Ok(()) => String::new(),
            Err(e) => e,
        };
        Ok(Response::new(ResSend { err }))
    }

    async fn read_msg(&self, request: Request<ReadMsg>) -> Result<Response<ResRead>, Status> {
        let req = request.into_inner();
        let hid = Arc::clone(&self.hid);
        let res = tokio::task::spawn_blocking(move || hid.read_feature(&req.device_path))
            .await
            .map_err(|e| Status::internal(format!("task join error: {e}")))?;
        let reply = match res {
            Ok(msg) => ResRead {
                err: String::new(),
                msg,
            },
            Err(e) => ResRead {
                err: e,
                msg: Vec::new(),
            },
        };
        Ok(Response::new(reply))
    }

    async fn send_raw_feature(
        &self,
        request: Request<SendMsg>,
    ) -> Result<Response<ResSend>, Status> {
        self.send_msg(request).await
    }

    async fn read_raw_feature(
        &self,
        request: Request<ReadMsg>,
    ) -> Result<Response<ResRead>, Status> {
        self.read_msg(request).await
    }

    async fn set_light_type(&self, _request: Request<SetLight>) -> Result<Response<Empty>, Status> {
        Ok(Response::new(Empty {}))
    }

    async fn upgrade_otagatt(
        &self,
        _request: Request<OtaUpgrade>,
    ) -> Result<Response<Self::upgradeOTAGATTStream>, Status> {
        let stream = tokio_stream::once(Ok(Progress {
            progress: 0.0,
            err: "OTA firmware update is disabled on Linux for safety".to_string(),
        }));
        Ok(Response::new(Box::pin(stream)))
    }

    async fn mute_microphone(
        &self,
        _request: Request<MuteMicrophone>,
    ) -> Result<Response<ResSend>, Status> {
        Ok(Response::new(ResSend { err: String::new() }))
    }

    async fn toggle_microphone_mute(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<ResSend>, Status> {
        Ok(Response::new(ResSend { err: String::new() }))
    }

    async fn get_microphone_mute(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<MicrophoneMuteStatus>, Status> {
        Ok(Response::new(MicrophoneMuteStatus {
            is_mute: false,
            err: String::new(),
        }))
    }

    async fn change_wireless_loop_status(
        &self,
        _request: Request<WirelessLoopStatus>,
    ) -> Result<Response<Empty>, Status> {
        Ok(Response::new(Empty {}))
    }

    async fn insert_db(&self, request: Request<InsertDb>) -> Result<Response<ResSend>, Status> {
        let req = request.into_inner();
        let err = match self.db.insert(&req.db_path, &req.key, &req.value) {
            Ok(()) => String::new(),
            Err(e) => e,
        };
        Ok(Response::new(ResSend { err }))
    }

    async fn delete_item_from_db(
        &self,
        request: Request<DeleteItem>,
    ) -> Result<Response<ResSend>, Status> {
        let req = request.into_inner();
        let err = match self.db.delete(&req.db_path, &req.key) {
            Ok(()) => String::new(),
            Err(e) => e,
        };
        Ok(Response::new(ResSend { err }))
    }

    async fn get_item_from_db(&self, request: Request<GetItem>) -> Result<Response<Item>, Status> {
        let req = request.into_inner();
        let reply = match self.db.get(&req.db_path, &req.key) {
            Ok(value) => Item {
                value,
                err_str: String::new(),
            },
            Err(e) => Item {
                value: Vec::new(),
                err_str: e,
            },
        };
        Ok(Response::new(reply))
    }

    async fn get_all_keys_from_db(
        &self,
        request: Request<GetAll>,
    ) -> Result<Response<AllList>, Status> {
        let req = request.into_inner();
        let reply = match self.db.get_all_keys(&req.db_path) {
            Ok(data) => AllList {
                data,
                err_str: String::new(),
            },
            Err(e) => AllList {
                data: Vec::new(),
                err_str: e,
            },
        };
        Ok(Response::new(reply))
    }

    async fn get_all_values_from_db(
        &self,
        request: Request<GetAll>,
    ) -> Result<Response<AllList>, Status> {
        let req = request.into_inner();
        let reply = match self.db.get_all_values(&req.db_path) {
            Ok(data) => AllList {
                data,
                err_str: String::new(),
            },
            Err(e) => AllList {
                data: Vec::new(),
                err_str: e,
            },
        };
        Ok(Response::new(reply))
    }

    async fn clean_dev(&self, _request: Request<ReadMsg>) -> Result<Response<ResSend>, Status> {
        Ok(Response::new(ResSend { err: String::new() }))
    }

    async fn get_version(&self, _request: Request<Empty>) -> Result<Response<Version>, Status> {
        Ok(Response::new(Version {
            base_version: "v190".to_string(),
            time_stamp: "20250113".to_string(),
        }))
    }

    async fn get_weather(
        &self,
        _request: Request<WeatherReq>,
    ) -> Result<Response<WeatherRes>, Status> {
        Ok(Response::new(WeatherRes {
            weather: String::new(),
        }))
    }
}
