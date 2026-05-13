//! HTTP server: picoserve router + JSON API + embedded single-page UI.
//!
//! State is a single `Mutex<ServoState>` that's locked briefly inside each
//! handler — there is only one PWM channel and HTTP requests are processed
//! one at a time, so contention is not a concern.

use embassy_net::Stack;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::mutex::Mutex;
use picoserve::{
    response::{File, Json},
    routing::{get, get_service, post},
    Config, Router, Server,
};
use serde::{Deserialize, Serialize};

use crate::servo::{ServoController, ServoModel, SERVOS};

const DEFAULT_MODEL_INDEX: usize = 0;
const PIN_LABEL: &str = "GPIO22 (PWM3A)";

pub struct ServoState {
    pub servo: ServoController,
    pub model_index: usize,
    pub value: i16,
}

impl ServoState {
    pub fn new(mut servo: ServoController) -> Self {
        let model = &SERVOS[DEFAULT_MODEL_INDEX];
        let value = model.neutral_value();
        servo.apply(model, value);
        Self { servo, model_index: DEFAULT_MODEL_INDEX, value }
    }

    fn apply(&mut self, model_index: usize, value: i16) {
        if let Some(model) = SERVOS.get(model_index) {
            self.model_index = model_index;
            self.value = value;
            self.servo.apply(model, value);
        }
    }

    fn detach(&mut self) {
        self.servo.detach();
    }

    fn snapshot(&self) -> StateResp {
        let model = &SERVOS[self.model_index];
        StateResp {
            model_index: self.model_index,
            value: self.value,
            pulse_us: self.servo.pulse_us(),
            attached: self.servo.attached(),
            refresh_hz: model.refresh_hz,
            pin_label: PIN_LABEL,
        }
    }
}

#[derive(Serialize)]
struct StateResp {
    model_index: usize,
    value: i16,
    pulse_us: u16,
    attached: bool,
    refresh_hz: u16,
    pin_label: &'static str,
}

#[derive(Serialize)]
struct ServosResp {
    servos: &'static [ServoModel],
    default_index: usize,
    pin_label: &'static str,
}

#[derive(Deserialize)]
struct SetReq {
    model_index: usize,
    value: i16,
}

pub type SharedState = Mutex<CriticalSectionRawMutex, ServoState>;

const INDEX_HTML: &str = include_str!("index.html");

#[embassy_executor::task]
pub async fn web_task(stack: Stack<'static>, state: &'static SharedState) -> ! {
    let app = Router::new()
        .route("/", get_service(File::html(INDEX_HTML)))
        .route(
            "/api/servos",
            get(|| async {
                Json(ServosResp {
                    servos: SERVOS,
                    default_index: DEFAULT_MODEL_INDEX,
                    pin_label: PIN_LABEL,
                })
            }),
        )
        .route(
            "/api/state",
            get(move || async move {
                let s = state.lock().await;
                Json(s.snapshot())
            }),
        )
        .route(
            "/api/set",
            post(move |Json(req): Json<SetReq>| async move {
                let mut s = state.lock().await;
                s.apply(req.model_index, req.value);
                Json(s.snapshot())
            }),
        )
        .route(
            "/api/detach",
            post(move || async move {
                let mut s = state.lock().await;
                s.detach();
                Json(s.snapshot())
            }),
        );

    let mut tcp_rx = [0u8; 1024];
    let mut tcp_tx = [0u8; 2048];
    let mut http_buf = [0u8; 2048];

    // Keep-alive matters for slider drags: each tick is one POST, and
    // reusing the same TCP connection saves the 3-way handshake every
    // time. Safe with our `pool_size = 1` server *only* because the JS
    // is strictly serial — see the corresponding note in index.html.
    static CONFIG: Config = Config::const_default().keep_connection_alive();

    Server::new(&app, &CONFIG, &mut http_buf)
        .listen_and_serve(0u32, stack, 80, &mut tcp_rx, &mut tcp_tx)
        .await
        .into_never()
}
