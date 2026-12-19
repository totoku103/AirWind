#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backend;
mod engine;
mod firewall;
mod fonts;
mod i18n;
mod instance;
mod ip;
mod pin;
mod preferences;
mod sync;
mod theme;
mod tray;

const APP_TITLE: &str = concat!("AirWind v", env!("CARGO_PKG_VERSION"));

#[cfg(target_env = "gnu")]
const NOTICES: &str =
    include_str!("../target/x86_64-pc-windows-gnu/release/THIRD_PARTY_NOTICES.txt");
#[cfg(not(target_env = "gnu"))]
const NOTICES: &str = include_str!("../../THIRD_PARTY_NOTICES.txt");

use eframe::egui::{self, FontId, RichText};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::time::Duration;

#[derive(Clone, Deserialize)]
struct Monitor {
    device: String,
    name: String,
    width: u32,
    height: u32,
    primary: bool,
    active: bool,
    virtual_: bool,
}

impl Monitor {
    fn label(&self) -> String {
        if self.virtual_ {
            crate::tr!(
                "확장 모니터 · {}",
                if self.active {
                    crate::tr!("활성")
                } else {
                    crate::tr!("전송 시 활성화")
                }
            )
        } else {
            format!("{} · {}×{}", self.name, self.width, self.height)
        }
    }
}

struct App {
    firewall: firewall::Panel,
    icon: egui::TextureHandle,
    snapshot_path: Option<std::path::PathBuf>,
    snapshot_requested: bool,
    snapshot_ready_at: Option<std::time::Instant>,
    backend: Option<backend::Backend>,
    ready: bool,
    components_failed: bool,
    components_ready: bool,
    components_status: String,
    driver_notice: Option<String>,
    closed: bool,
    closing: bool,
    pending: HashMap<u64, String>,
    next_id: u64,
    devices: Vec<(String, String, bool)>,
    device: usize,
    monitors: Vec<Monitor>,
    source: usize,
    extending: bool,
    height: u32,
    fps: u32,
    audio: bool,
    responsive: bool,
    hardware: bool,
    overlay: bool,
    auto_scan: bool,
    streaming: bool,
    sync_ms: i32,
    sync_draft: String,
    sync_error: Option<String>,
    applied: Option<i32>,
    host: String,
    status: String,
    error: Option<String>,
    logs: VecDeque<String>,
    last_logged_status: String,
    last_logged_error: Option<String>,
    last_logged_sync: Option<String>,
    settings_open: bool,
    pair_dialog: bool,
    pin: String,
    network: String,
    calibration_phase: Option<String>,
    calibration_count: u64,
    calibration_result: Option<i32>,
}

impl App {
    fn new(
        cc: &eframe::CreationContext<'_>,
        saved: std::io::Result<preferences::Preferences>,
    ) -> Self {
        cc.egui_ctx.set_fonts(fonts::definitions());
        theme::install(&cc.egui_ctx);
        if !std::env::args().any(|arg| arg == "--snapshot") {
            tray::install(cc);
        }
        let mut style = (*cc.egui_ctx.style_of(egui::Theme::Dark)).clone();
        style.spacing.item_spacing = egui::vec2(8.0, 4.0);
        style.spacing.button_padding = egui::vec2(10.0, 4.0);
        style
            .text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(14.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, FontId::proportional(14.0));
        style
            .text_styles
            .insert(egui::TextStyle::Small, FontId::proportional(12.0));
        cc.egui_ctx.set_style_of(egui::Theme::Dark, style);
        let result = backend::Backend::launch(cc.egui_ctx.clone());
        let error = result.as_ref().err().cloned().or_else(|| {
            saved
                .as_ref()
                .err()
                .map(|_| crate::tr!("설정을 읽을 수 없습니다. 기본값을 사용합니다.").into())
        });
        let saved = saved.unwrap_or_default();
        let icon = eframe::icon_data::from_png_bytes(include_bytes!(concat!(
            env!("OUT_DIR"),
            "/airwind-window-icon.png"
        )))
        .expect("Embedded AirWind icon");
        let icon = cc.egui_ctx.load_texture(
            "airwind-icon",
            egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            ),
            egui::TextureOptions::LINEAR,
        );
        Self {
            firewall: firewall::Panel::new(),
            icon,
            snapshot_path: std::env::args()
                .skip_while(|arg| arg != "--snapshot")
                .nth(1)
                .map(Into::into),
            snapshot_requested: false,
            snapshot_ready_at: None,
            backend: result.ok(),
            ready: false,
            components_failed: false,
            components_ready: false,
            components_status: crate::tr!("영상 구성요소 확인 중…").into(),
            driver_notice: None,
            closed: false,
            closing: false,
            pending: HashMap::new(),
            next_id: 1,
            devices: vec![],
            device: 0,
            monitors: vec![],
            source: 0,
            extending: !(std::env::args().any(|arg| arg == "--snapshot")
                && std::env::args().any(|arg| arg == "--preview-share")),
            height: 1080,
            fps: 60,
            audio: true,
            responsive: saved.responsive,
            hardware: true,
            overlay: true,
            auto_scan: saved.auto_scan,
            streaming: false,
            sync_ms: saved.sync_ms,
            sync_draft: saved.sync_ms.to_string(),
            sync_error: None,
            applied: None,
            host: String::new(),
            status: crate::tr!("연결 준비 중…").into(),
            error: if std::env::args().any(|arg| arg == "--snapshot")
                && std::env::args().any(|arg| arg == "--preview-pin-required")
            {
                Some(crate::tr!("먼저 PIN 인증을 완료하세요.").into())
            } else {
                error
            },
            logs: VecDeque::new(),
            last_logged_status: String::new(),
            last_logged_error: None,
            last_logged_sync: None,
            settings_open: std::env::args().any(|arg| arg == "--snapshot")
                && std::env::args().any(|arg| arg == "--preview-settings"),
            pair_dialog: std::env::args().any(|arg| arg == "--snapshot")
                && std::env::args().any(|arg| arg == "--preview-pin"),
            pin: String::new(),
            network: String::new(),
            calibration_phase: None,
            calibration_count: 0,
            calibration_result: None,
        }
    }

    fn send(&mut self, action: &str, mut request: Value) {
        request["action"] = json!(action);
        request["id"] = json!(self.next_id);
        let result = self
            .backend
            .as_mut()
            .ok_or_else(|| String::from(crate::tr!("전송 엔진이 없습니다.")))
            .and_then(|backend| backend.send(request));
        match result {
            Ok(()) => {
                self.pending.insert(self.next_id, action.into());
                self.next_id += 1;
                self.record_messages();
                let progress = match action {
                    "scan" => Some(crate::tr!("장치 검색 중…")),
                    "add_device" => Some(crate::tr!("IP 주소로 장치 추가 중…")),
                    "pair" => Some(crate::tr!("PIN 인증 준비 중…")),
                    "pin" => Some(crate::tr!("PIN 인증 확인 중…")),
                    "start" => Some(crate::tr!("화면 전송 준비 중…")),
                    "test" => Some(crate::tr!("영상·소리 테스트 준비 중…")),
                    "calibrate" => Some(crate::tr!("공·소리 보정 테스트 준비 중…")),
                    "stop" => Some(crate::tr!("전송 종료와 화면 복원 중…")),
                    "recover" => Some(crate::tr!("화면 구성 복원 중…")),
                    "install" => Some(crate::tr!("확장 모니터 드라이버 설치 중…")),
                    "monitors" => Some(crate::tr!("모니터 목록 갱신 중…")),
                    "reset_connections" => Some(crate::tr!("Apple TV 연결 초기화 중…")),
                    "shutdown" => Some(crate::tr!("화면 복원 후 종료 중…")),
                    _ => None,
                };
                if let Some(progress) = progress {
                    self.status = progress.into();
                    self.record_messages();
                }
            }
            Err(error) => {
                self.error = Some(error);
                self.ready = false;
            }
        }
    }

    fn busy(&self) -> bool {
        self.pending.values().any(|action| {
            !["sync", "overlay", "select", "monitors", "tap"].contains(&action.as_str())
        })
    }

    fn log(&mut self, message: String) {
        if self.logs.len() >= 200 {
            self.logs.pop_front();
        }
        self.logs.push_back(message);
    }

    fn record_messages(&mut self) {
        if self.status != self.last_logged_status {
            self.last_logged_status = self.status.clone();
            self.log(self.status.clone());
        }
        let error = self.error.clone().or(self.sync_error.clone());
        if error != self.last_logged_error {
            if let Some(error) = &error {
                self.log(crate::tr!("[오류] {error}", error = error));
            }
            self.last_logged_error = error;
        }
        let sync = self.streaming.then(|| match self.applied {
            Some(ms) if ms == self.sync_ms => crate::tr!("송신 확인 {ms:+}ms", ms = ms),
            Some(ms) => crate::tr!("요청 {:+}ms · 송신 확인 {ms:+}ms", self.sync_ms, ms = ms),
            None => crate::tr!("송신 확인 대기 중").into(),
        });
        if sync != self.last_logged_sync {
            if let Some(sync) = &sync {
                self.log(sync.clone());
            }
            self.last_logged_sync = sync;
        }
    }

    fn set_monitors(&mut self, data: Value) {
        // "virtual" is renamed below to avoid a reserved Rust identifier.
        self.monitors = data
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| {
                let mut value = item.clone();
                value["virtual_"] = value["virtual"].clone();
                serde_json::from_value(value).ok()
            })
            .collect();
        self.source = 0;
    }

    fn events(&mut self, ctx: &egui::Context) {
        let events: Vec<Value> = self
            .backend
            .as_ref()
            .map(|backend| backend.events.try_iter().collect())
            .unwrap_or_default();
        for message in events {
            let data = message["data"].clone();
            if let Some(event) = message["event"].as_str() {
                match event {
                    "ready" => {
                        self.ready = true;
                        self.apply_sync();

                        self.set_monitors(data["monitors"].clone());
                        self.status =
                            crate::tr!("TV 목록 오른쪽에서 장치 검색을 시작하세요.").into();
                        if self.auto_scan {
                            self.send("scan", json!({}));
                        }
                    }
                    "state" => {
                        self.status = data.as_str().unwrap_or("").into();
                    }
                    "component_state" => {
                        self.components_status = data.as_str().unwrap_or("").into();
                    }
                    "components_ready" => {
                        self.components_ready = true;
                        self.components_failed = false;
                    }
                    "components_failed" => {
                        self.components_failed = true;
                        self.components_status = data.as_str().unwrap_or("").into();
                    }
                    "error" => {
                        let error = data.as_str().unwrap_or(crate::tr!("전송 실패"));
                        self.firewall.on_error(error);
                        self.error = Some(error.into());
                    }
                    "stopped" => {
                        self.pending.retain(|_, action| {
                            !["start", "test", "calibrate", "stop"].contains(&action.as_str())
                        });
                        self.streaming = false;
                        self.applied = None;
                        self.calibration_phase = None;
                        self.status =
                            crate::tr!("전송 종료 · 화면 복원 완료 여부를 진단에서 확인하세요.")
                                .into();
                        self.send("monitors", json!({}));
                    }
                    "sync_applied" => {
                        self.applied = data["requested_ms"]
                            .as_i64()
                            .map(|v| sync::to_display(v as i32));
                    }
                    "calibration" => {
                        self.calibration_phase = data["phase"].as_str().map(String::from);
                        self.calibration_count = 0;
                    }
                    "network_health" => {
                        self.network = match data["response_ms"].as_f64() {
                            Some(ms) => crate::tr!("연결 응답 {ms:.1}ms", ms = ms),
                            None => crate::tr!("연결 응답 없음").into(),
                        };
                    }
                    "closed" => {
                        self.closed = true;
                    }
                    "engine_exited" => {
                        self.ready = false;
                        if self.closing {
                            self.closed = true;
                        } else {
                            self.streaming = false;
                            self.pending.clear();
                            self.error = Some(crate::tr!("전송 엔진이 종료됐습니다. 앱을 다시 실행하고 필요하면 화면 구성을 복원하세요.").into());
                        }
                    }
                    _ => {}
                }
            } else if let Some(id) = message["id"].as_u64() {
                let action = self.pending.remove(&id).unwrap_or_default();
                if let Some(error) = message["error"].as_str() {
                    self.firewall.on_error(error);
                    self.error = Some(error.into());
                    if ["start", "test", "calibrate"].contains(&action.as_str()) {
                        self.streaming = false;
                        self.calibration_phase = None;
                    }
                    self.record_messages();
                    continue;
                }
                match action.as_str() {
                    "scan" | "add_device" => {
                        self.devices = serde_json::from_value(data).unwrap_or_default();
                        self.device = if action == "add_device" {
                            self.device.min(self.devices.len().saturating_sub(1))
                        } else {
                            0
                        };
                        self.status = if self.devices.is_empty() {
                            crate::tr!("Apple TV를 찾지 못했습니다.")
                        } else if action == "add_device" {
                            crate::tr!("IP 주소의 장치를 목록에 추가했습니다.")
                        } else {
                            crate::tr!("연결 준비 완료")
                        }
                        .into();
                        if !self.devices.is_empty() {
                            self.send("select", json!({"index":self.device}));
                        }
                    }
                    "monitors" => {
                        self.set_monitors(data);
                        self.status = crate::tr!("모니터 목록 갱신 완료").into();
                    }
                    "pair" => {
                        self.error = None;
                        self.pair_dialog = data.as_bool().unwrap_or(false);
                        self.pin.clear();
                        if !self.pair_dialog {
                            self.status =
                                crate::tr!("이 장치는 PIN 인증 없이 연결할 수 있습니다.").into();
                        } else {
                            self.status = crate::tr!("TV에 표시된 PIN을 입력하세요.").into();
                        }
                    }
                    "reset_connections" => {
                        self.devices.clear();
                        self.device = 0;
                        self.host.clear();
                        self.pin.clear();
                        self.pair_dialog = false;
                        self.network.clear();
                        self.logs.clear();
                        self.error = None;
                        self.status =
                            crate::tr!("연결 초기화 완료 · 장치 검색부터 다시 진행하세요.").into();
                    }
                    "pin" => {
                        self.error = None;
                        self.pair_dialog = false;
                        self.pin.clear();
                        if let Some(device) = self.devices.get_mut(self.device) {
                            device.2 = true;
                        }
                        self.status = crate::tr!("PIN 인증 완료").into();
                    }
                    "recover" => {
                        self.status = if data == true {
                            crate::tr!("화면 구성을 복원했습니다.")
                        } else {
                            crate::tr!("복원할 화면 구성이 없습니다.")
                        }
                        .into();
                        self.send("monitors", json!({}));
                    }
                    "install" => {
                        self.driver_notice = Some(engine::driver::result_message(&data));
                        self.status = self.driver_notice.clone().unwrap();
                        self.send("monitors", json!({}));
                    }
                    "tap" => {
                        self.calibration_phase = data["phase"].as_str().map(String::from);
                        self.calibration_count = data["count"].as_u64().unwrap_or(0);
                        self.calibration_result = data["result_ms"]
                            .as_i64()
                            .map(|v| sync::to_display(v as i32));
                    }
                    _ => {}
                }
            }
            self.record_messages();
        }
        if self.closed && self.closing {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn save_settings(&self, auto_scan: bool, language: i18n::Language) -> std::io::Result<()> {
        preferences::save(
            &preferences::path()?,
            &preferences::Preferences {
                auto_scan,
                language,
                responsive: self.responsive,
                sync_ms: self.sync_ms,
            },
        )
    }
    fn apply_sync(&mut self) {
        self.send(
            "sync",
            json!({"milliseconds":sync::to_internal(self.sync_ms)}),
        );
    }
    fn set_sync(&mut self, value: i32) {
        if !(sync::MIN_MS..=sync::MAX_MS).contains(&value) {
            return;
        }
        self.sync_ms = value;
        self.sync_draft = value.to_string();
        self.sync_error = None;
        self.apply_sync();
        if self
            .save_settings(self.auto_scan, i18n::language())
            .is_err()
        {
            self.sync_error = Some(i18n::language().select("싱크와 응답 설정을 저장하지 못했습니다. 이번 실행에만 적용됩니다.", "Could not save sync and response settings. Changes apply only to this session.").into());
        }
    }

    fn start(&mut self, test: bool) {
        let source = self.sources().get(self.source).cloned();
        if !test && source.is_none() {
            return;
        }
        self.error = None;
        self.applied = None;
        self.streaming = true;
        self.send(
            if test { "test" } else { "start" },
            json!({
                "index":self.device, "height":self.height, "fps":self.fps, "audio":self.audio,
                "responsive": self.responsive,
                "hardware": self.hardware,
                "extend":self.extending, "monitor":source.map(|m|m.device)
            }),
        );
    }

    fn sources(&self) -> Vec<Monitor> {
        self.monitors
            .iter()
            .filter(|m| {
                if self.extending {
                    m.virtual_ && !m.primary
                } else {
                    m.active
                }
            })
            .cloned()
            .collect()
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add(egui::Image::new(&self.icon).fit_to_exact_size(egui::vec2(28.0, 28.0)));
            ui.label(RichText::new(APP_TITLE).font(theme::bold(20.)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_sized(
                        [36., 32.],
                        egui::Button::new(RichText::new("⚙").size(22.)).frame(false),
                    )
                    .on_hover_text(crate::tr!("설정 · 연결 · 진단 열기"))
                    .clicked()
                {
                    self.settings_open = true;
                    self.firewall.refresh();
                }
                if self.firewall.needs_attention()
                    && ui
                        .add(
                            egui::Button::new(
                                RichText::new(
                                    i18n::language().select("방화벽 설정", "Firewall setup"),
                                )
                                .small()
                                .color(theme::MINT),
                            )
                            .frame(false),
                        )
                        .clicked()
                {
                    self.settings_open = true;
                    self.firewall.refresh();
                }
            });
        });
        ui.separator();
        let paired = self.devices.get(self.device).is_some_and(|d| d.2);
        theme::connection(ui, paired, self.streaming);
        ui.spacing_mut().item_spacing.y = 9.;
        ui.spacing_mut().interact_size.y = 36.;
        ui.add_space(5.);
        let free = self.ready && !self.busy() && !self.streaming && !self.closing;
        ui.add_enabled_ui(free, |ui| {
            let selected = self
                .devices
                .get(self.device)
                .map(|d| d.0.clone())
                .unwrap_or(crate::tr!("Apple TV 선택").into());
            let previous = self.device;
            ui.horizontal(|ui| {
                if paired {
                    ui.colored_label(theme::MINT, "●");
                    if ui
                        .add(egui::Button::new(crate::tr!("인증 완료")).frame(false))
                        .on_hover_text(crate::tr!("PIN 인증"))
                        .clicked()
                    {
                        self.send("pair", json!({"index":self.device}));
                    }
                } else if !self.devices.is_empty() && ui.button(crate::tr!("PIN 인증")).clicked()
                {
                    self.send("pair", json!({"index":self.device}));
                }
                let list_width = ui.available_width() - 48.;
                egui::ComboBox::from_id_salt("device")
                    .width(list_width)
                    .truncate()
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        for (index, device) in self.devices.iter().enumerate() {
                            ui.selectable_value(&mut self.device, index, &device.0)
                                .on_hover_text(&device.1);
                        }
                    });
                if ui
                    .add_sized([40., 36.], egui::Button::new(RichText::new("↻").size(20.)))
                    .on_hover_text(crate::tr!("장치 검색"))
                    .clicked()
                {
                    self.error = None;
                    self.send("scan", json!({}));
                }
            });
            if previous != self.device {
                self.send("select", json!({"index":self.device}));
            }
        });
        ui.add_enabled_ui(free, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                let width = ui.available_width() / 2.;
                for (extend, title) in [
                    (false, crate::tr!("모니터 공유")),
                    (true, crate::tr!("확장 모니터")),
                ] {
                    let selected = self.extending == extend;
                    let text = RichText::new(title).size(16.).color(if selected {
                        egui::Color32::WHITE
                    } else {
                        ui.visuals().weak_text_color()
                    });
                    let r = ui.add_sized([width, 40.], egui::Button::new(text).frame(false));
                    ui.painter().hline(
                        r.rect.x_range(),
                        r.rect.bottom(),
                        if selected || r.hovered() {
                            egui::Stroke::new(2., theme::MINT)
                        } else {
                            egui::Stroke::new(1., theme::LINE)
                        },
                    );
                    if r.clicked() && !selected {
                        self.extending = extend;
                        self.source = 0;
                    }
                }
            });
            let sources = self.sources();
            egui::ComboBox::from_id_salt("source")
                .width(ui.available_width())
                .truncate()
                .selected_text(
                    sources
                        .get(self.source)
                        .map(Monitor::label)
                        .unwrap_or(crate::tr!("사용할 모니터 없음").into()),
                )
                .show_ui(ui, |ui| {
                    for (index, monitor) in sources.iter().enumerate() {
                        ui.selectable_value(&mut self.source, index, monitor.label());
                    }
                });
        });
        egui::Frame::new()
            .stroke(egui::Stroke::new(1., theme::LINE))
            .corner_radius(7)
            .inner_margin(egui::Margin::symmetric(12, 2))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    theme::speaker(ui, self.audio);
                    if Self::setting_toggle(ui, crate::tr!("시스템 소리 포함"), free, self.audio)
                    {
                        self.audio = !self.audio;
                    }
                });
            });
        self.record_messages();
        let error = self.error.as_ref().or(self.sync_error.as_ref());
        let status = error.unwrap_or(if !self.components_ready {
            &self.components_status
        } else {
            &self.status
        });
        let color = if error.is_some() {
            ui.visuals().error_fg_color
        } else {
            ui.visuals().weak_text_color()
        };
        ui.add(egui::Label::new(RichText::new(status).small().color(color)).truncate())
            .on_hover_text(status);
        ui.add_space((ui.available_height() - 58.).max(0.));
        let available = free
            && self.components_ready
            && !self.devices.is_empty()
            && self.sources().get(self.source).is_some();
        let label = if self.streaming {
            crate::tr!("전송 중지")
        } else if self.extending {
            crate::tr!("확장 모니터 시작")
        } else {
            crate::tr!("화면 공유 시작")
        };
        let active = !self.closing && self.ready && !self.busy() && (self.streaming || available);
        if ui
            .add_enabled(
                active,
                egui::Button::new((
                    egui::Atom::grow(),
                    RichText::new(label)
                        .font(theme::bold(18.))
                        .color(egui::Color32::from_rgb(7, 22, 22)),
                    egui::Atom::grow(),
                ))
                .fill(if self.streaming {
                    egui::Color32::from_rgb(255, 141, 125)
                } else {
                    theme::MINT
                })
                .stroke(egui::Stroke::NONE)
                .min_size(egui::vec2(ui.available_width(), 48.0)),
            )
            .clicked()
        {
            if self.streaming {
                self.send("stop", json!({}));
            } else {
                self.start(false);
            }
        }
    }
    fn video_settings(&mut self, ui: &mut egui::Ui, free: bool) {
        ui.add_enabled_ui(free, |ui| {
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (resolution_label, _) =
                    ui.allocate_exact_size(egui::vec2(76.0, 30.0), egui::Sense::hover());
                let resolution = ui.allocate_ui_with_layout(
                    egui::vec2(100.0, 30.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        egui::ComboBox::from_id_salt("resolution")
                            .width(100.0)
                            .selected_text(RichText::new(format!("{}p", self.height)).size(14.0))
                            .show_ui(ui, |ui| {
                                for value in [1080, 720] {
                                    ui.selectable_value(
                                        &mut self.height,
                                        value,
                                        format!("{value}p"),
                                    );
                                }
                            })
                    },
                );
                ui.painter().text(
                    egui::pos2(
                        resolution_label.left(),
                        resolution.inner.response.rect.center().y,
                    ),
                    egui::Align2::LEFT_CENTER,
                    crate::tr!("최대 해상도"),
                    FontId::proportional(14.0),
                    ui.visuals().text_color(),
                );
                ui.add_space((ui.available_width() - 140.0).max(0.0));
                let (fps_label, _) =
                    ui.allocate_exact_size(egui::vec2(32.0, 30.0), egui::Sense::hover());
                let fps = ui.allocate_ui_with_layout(
                    egui::vec2(100.0, 30.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        egui::ComboBox::from_id_salt("fps")
                            .width(100.0)
                            .selected_text(RichText::new(self.fps.to_string()).size(14.0))
                            .show_ui(ui, |ui| {
                                for value in [60, 30, 15] {
                                    ui.selectable_value(&mut self.fps, value, value.to_string());
                                }
                            })
                    },
                );
                ui.painter().text(
                    egui::pos2(fps_label.left(), fps.inner.response.rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    "FPS",
                    FontId::proportional(14.0),
                    ui.visuals().text_color(),
                );
            });
        });
        ui.separator();
        ui.label(RichText::new(crate::tr!("영상·소리 싱크")).strong());
        let measuring = self
            .calibration_phase
            .as_deref()
            .is_some_and(|p| p != "done");
        ui.add_enabled_ui(self.ready && !self.closing && !measuring, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.add_sized([66.0, 30.0], egui::Label::new(crate::tr!("최종 보정")));
                if ui
                    .add_enabled(
                        self.sync_ms > sync::MIN_MS,
                        egui::Button::new("−").min_size(egui::vec2(30.0, 30.0)),
                    )
                    .clicked()
                {
                    self.set_sync((self.sync_ms - 10).max(sync::MIN_MS));
                }
                let response = ui.add_sized(
                    [88.0, 30.0],
                    egui::TextEdit::singleline(&mut self.sync_draft)
                        .desired_width(88.0)
                        .horizontal_align(egui::Align::Center)
                        .margin(egui::vec2(6.0, 5.0))
                        .font(FontId::proportional(16.0)),
                );
                if response.lost_focus()
                    || (response.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                {
                    match sync::parse(&self.sync_draft) {
                        Ok(value) => self.set_sync(value),
                        Err(error) => {
                            self.sync_error = Some(error.into());
                            self.sync_draft = self.sync_ms.to_string();
                        }
                    }
                }
                if response.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.sync_draft = self.sync_ms.to_string();
                    self.sync_error = None;
                }
                if ui
                    .add_enabled(
                        self.sync_ms < sync::MAX_MS,
                        egui::Button::new("+").min_size(egui::vec2(30.0, 30.0)),
                    )
                    .clicked()
                {
                    self.set_sync((self.sync_ms + 10).min(sync::MAX_MS));
                }
                ui.add_sized([24.0, 30.0], egui::Label::new("ms"));
                ui.add_space((ui.available_width() - 64.0).max(0.0));
                if ui
                    .add_sized([64.0, 30.0], egui::Button::new(crate::tr!("기본값")))
                    .clicked()
                {
                    self.set_sync(sync::DEFAULT_MS);
                }
            });
        });
        if let Some(phase) = self.calibration_phase.clone() {
            let label = match phase.as_str() {
                "visual" => crate::tr!("공의 충돌에 맞춰 클릭 · {}/5", self.calibration_count),
                "audio_ready" => crate::tr!("소리 측정 시작").into(),
                "audio" => crate::tr!("소리에 맞춰 클릭 · {}/5", self.calibration_count),
                "preparing" => crate::tr!("공의 충돌에 맞춰 클릭").into(),
                _ => crate::tr!("측정 완료").into(),
            };
            if phase != "done"
                && ui
                    .add_enabled(phase != "preparing", egui::Button::new(label))
                    .clicked()
            {
                self.send("tap", json!({}));
            }
            if let Some(result) = self.calibration_result {
                ui.horizontal(|ui| {
                    ui.label(crate::tr!("계산값 {result:+}ms", result = result));
                    if ui.button(crate::tr!("계산값 적용")).clicked() {
                        self.set_sync(result);
                    }
                });
            }
        } else if ui
            .add_enabled(
                free && self.components_ready && !self.devices.is_empty(),
                egui::Button::new((
                    egui::Atom::grow(),
                    crate::tr!("공·소리 테스트로 맞추기"),
                    egui::Atom::grow(),
                ))
                .min_size(egui::vec2(ui.available_width(), 28.0)),
            )
            .clicked()
        {
            self.streaming = true;
            self.calibration_result = None;
            self.calibration_phase = Some("preparing".into());
            self.send("calibrate", json!({"index":self.device,"audio":true,"responsive":self.responsive,"hardware":self.hardware}));
        }
    }
    fn message_area(&mut self, ui: &mut egui::Ui) {
        self.record_messages();
        let height =
            ui.text_style_height(&egui::TextStyle::Small) * 4.0 + ui.spacing().item_spacing.y * 3.0;
        let message_width = ui.available_width();
        egui::Frame::new()
            .stroke(egui::Stroke::new(1.0_f32, theme::LINE))
            .corner_radius(4)
            .fill(ui.visuals().extreme_bg_color)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_min_size(egui::vec2(message_width - 20.0, height));
                egui::ScrollArea::vertical()
                    .id_salt("settings_message_log")
                    .max_height(height)
                    .min_scrolled_height(height)
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        if self.ready && !self.monitors.iter().any(|monitor| monitor.virtual_) {
                            ui.small(crate::tr!(
                                "확장 모니터를 사용하려면 드라이버를 설치하세요."
                            ));
                        }
                        if !self.network.is_empty() {
                            ui.small(&self.network);
                            ui.small(crate::tr!("연결 응답은 TV 표시 지연과 다릅니다."));
                        }
                        for message in &self.logs {
                            let mut text = RichText::new(message).small();
                            if message.starts_with("[오류]") || message.starts_with("[Error]") {
                                text = text.color(ui.visuals().error_fg_color);
                            }
                            ui.add(egui::Label::new(text).wrap());
                        }
                    });
            });
    }

    fn setting_toggle(ui: &mut egui::Ui, label: &str, enabled: bool, value: bool) -> bool {
        ui.horizontal(|ui| {
            ui.label(label);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(enabled, |ui| {
                    let r = ui.add_sized(
                        [48., 30.],
                        egui::Button::new("").frame(false).selected(value),
                    );
                    r.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::Checkbox,
                            enabled,
                            value,
                            label,
                        )
                    });
                    let center = r.rect.center();
                    let track = egui::Rect::from_center_size(center, egui::vec2(44., 22.));
                    let fill = if value { theme::MINT } else { theme::LINE };
                    ui.painter().rect_filled(track, 11, fill);
                    ui.painter().circle_filled(
                        center + egui::vec2(if value { 11. } else { -11. }, 0.),
                        9.,
                        egui::Color32::WHITE,
                    );
                    if r.hovered() || r.has_focus() {
                        ui.painter().rect_stroke(
                            track.expand(2.),
                            13,
                            egui::Stroke::new(1., theme::MINT),
                            egui::StrokeKind::Outside,
                        );
                    }
                    r.clicked()
                })
                .inner
            })
            .inner
        })
        .inner
    }

    fn settings_ui(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 4.0);
        let free = self.ready && !self.busy() && !self.streaming && !self.closing;
        let panel_width = ui.available_width() - 20.0;
        if !self.components_ready {
            ui.heading(crate::tr!("영상 구성요소 준비"));
            ui.small(crate::tr!("FFmpeg는 첫 실행 시 GitHub 배포처에서 별도로 받습니다. 이후에는 저장된 파일을 사용합니다."));
            ui.label(&self.components_status);
            if self.components_failed {
                if ui
                    .add_enabled(free, egui::Button::new(crate::tr!("다시 다운로드")))
                    .clicked()
                {
                    self.components_failed = false;
                    self.send("prepare_components", json!({}));
                }
            } else if ui
                .add_enabled(free, egui::Button::new(crate::tr!("다운로드 취소")))
                .clicked()
            {
                self.send("cancel_components", json!({}));
            }
            ui.separator();
        }
        if let Some(notice) = &self.driver_notice {
            ui.colored_label(theme::MINT, notice);
            ui.separator();
        }
        theme::section_frame().show(ui, |ui| {
            ui.set_width(panel_width);
            ui.label(
                RichText::new(crate::tr!("설정"))
                    .strong()
                    .color(theme::MINT),
            );
            let mut language = i18n::language();
            ui.add_enabled_ui(!self.closing, |ui| {
                ui.horizontal(|ui| {
                    ui.label(crate::tr!("언어 / Language"));
                    egui::ComboBox::from_id_salt("language")
                        .selected_text(language.name())
                        .show_ui(ui, |ui| {
                            for option in [i18n::Language::Korean, i18n::Language::English] {
                                ui.selectable_value(&mut language, option, option.name());
                            }
                        });
                });
            });
            if language != i18n::language() {
                match self.save_settings(self.auto_scan, language) {
                    Ok(()) => {
                        i18n::set_language(language);
                        self.status = crate::tr!("언어 설정을 변경했습니다.").into();
                    }
                    Err(_) => {
                        self.error = Some(
                            crate::tr!("언어 설정을 저장하지 못했습니다. 다시 시도하세요.").into(),
                        )
                    }
                }
            }
            ui.separator();
            if Self::setting_toggle(ui, crate::tr!("빠른 화면 응답"), free, self.responsive) {
                self.responsive = !self.responsive;
                self.set_sync(if self.responsive { 0 } else { 500 });
            }
            ui.small(if self.responsive {
                crate::tr!("짧은 버퍼 · 기본 보정 0ms. 소리가 어긋나면 싱크를 조절하세요.")
            } else {
                crate::tr!("여유 버퍼 · 전환 시 이전 기본 보정 +500ms 적용.")
            });
            if Self::setting_toggle(ui, crate::tr!("GPU 인코딩 자동 사용"), free, self.hardware)
            {
                self.hardware = !self.hardware;
            }
            ui.small(crate::tr!(
                "NVIDIA 인코더 준비 실패 시 CPU 인코더를 사용합니다."
            ));
            if Self::setting_toggle(ui, crate::tr!("시스템 소리 포함"), free, self.audio) {
                self.audio = !self.audio;
            }
            if Self::setting_toggle(
                ui,
                crate::tr!("TV 상태 오버레이"),
                self.ready && !self.closing,
                self.overlay,
            ) {
                self.overlay = !self.overlay;
                self.send("overlay", json!({"enabled":self.overlay}));
            }
            if Self::setting_toggle(
                ui,
                crate::tr!("실행 시 자동 검색"),
                !self.closing,
                self.auto_scan,
            ) {
                let next = !self.auto_scan;
                match self.save_settings(next, i18n::language()) {
                    Ok(()) => self.auto_scan = next,
                    Err(_) => {
                        self.error = Some(
                            crate::tr!("자동 검색 설정을 저장하지 못했습니다. 다시 시도하세요.")
                                .into(),
                        )
                    }
                }
            }
            if self.ready && !self.monitors.iter().any(|monitor| monitor.virtual_) {
                if ui
                    .add_enabled(
                        free,
                        egui::Button::new(crate::tr!("확장 모니터 드라이버 설치")),
                    )
                    .clicked()
                {
                    self.send("install", json!({}));
                }
            }
        });
        theme::section_frame().show(ui, |ui| {
            ui.set_width(panel_width);
            ui.label(RichText::new(crate::tr!("연결")).strong().color(theme::MINT));
            ui.add_enabled_ui(free, |ui| {
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                    let width = ui.available_width() - 100.0;
                    let mut host_input = ip::Input(&mut self.host);
                    ui.add_sized([width, 30.0], egui::TextEdit::singleline(&mut host_input)
                        .hint_text(crate::tr!("추가할 장치의 IP 주소")).desired_width(width)
                        .margin(egui::vec2(6.0, 6.0)));
                    if ui.add_enabled(ip::valid(&self.host), egui::Button::new(crate::tr!("추가"))
                        .min_size(egui::vec2(92.0, 30.0))).clicked() {
                        self.error = None;
                        self.send("add_device", json!({"host":self.host}));
                    }
                });
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                    let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
                    if ui.add_sized([width, 30.0], egui::Button::new(crate::tr!("PC 모니터 목록 갱신"))).clicked() {
                        self.send("monitors", json!({}));
                    }
                    if ui.add_sized([width, 30.0], egui::Button::new(crate::tr!("TV 인증·검색 초기화")))
                        .on_hover_text(crate::tr!("저장된 모든 인증 정보와 장치 목록을 비웁니다. 장치 검색부터 다시 진행합니다."))
                        .clicked() {
                        self.error = None;
                        self.send("reset_connections", json!({}));
                    }
                });
            });
        });
        theme::section_frame().show(ui, |ui| {
            ui.set_width(panel_width);
            ui.label(
                RichText::new(crate::tr!("진단"))
                    .strong()
                    .color(theme::MINT),
            );
            ui.add_enabled_ui(free, |ui| {
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                    let width = (ui.available_width() - 8.0) / 2.0;
                    if ui
                        .add_enabled(
                            self.components_ready && !self.devices.is_empty(),
                            egui::Button::new((
                                egui::Atom::grow(),
                                crate::tr!("TV 영상·소리 테스트"),
                                egui::Atom::grow(),
                            ))
                            .min_size(egui::vec2(width, 30.0)),
                        )
                        .clicked()
                    {
                        self.settings_open = false;
                        self.start(true);
                    }
                    if ui
                        .add_sized(
                            [width, 30.0],
                            egui::Button::new(crate::tr!("PC 화면 구성 복원")),
                        )
                        .clicked()
                    {
                        self.send("recover", json!({}));
                    }
                });
            });
        });
        theme::section_frame().show(ui, |ui| {
            ui.set_width(panel_width);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(
                RichText::new(crate::tr!("정보"))
                    .strong()
                    .color(theme::MINT),
            );
            ui.small(concat!("AirWind v", env!("CARGO_PKG_VERSION"), " · MIT"));
            ui.hyperlink_to("support@therene.co.kr", "mailto:support@therene.co.kr");
            ui.small(crate::tr!("오픈소스 라이브러리 및 라이선스"));
            for (name, license, url) in [
                (
                    "eframe / egui",
                    "MIT / Apache-2.0",
                    "https://github.com/emilk/egui",
                ),
                ("Tokio", "MIT", "https://tokio.rs/"),
                (
                    "mdns-sd",
                    "Apache-2.0 / MIT",
                    "https://github.com/keepsimple1/mdns-sd",
                ),
                (
                    "serde / serde_json",
                    "MIT / Apache-2.0",
                    "https://github.com/serde-rs/serde",
                ),
                ("plist", "MIT", "https://github.com/ebarnard/rust-plist"),
                (
                    "image",
                    "MIT / Apache-2.0",
                    "https://github.com/image-rs/image",
                ),
                (
                    "RustCrypto",
                    "MIT / Apache-2.0",
                    "https://github.com/RustCrypto",
                ),
                (
                    "Ed25519 / X25519",
                    "BSD-3-Clause",
                    "https://github.com/dalek-cryptography",
                ),
                ("wasapi", "MIT", "https://github.com/HEnquist/wasapi-rs"),
                (
                    "windows-sys",
                    "MIT / Apache-2.0",
                    "https://github.com/microsoft/windows-rs",
                ),
                (
                    "FFmpeg 9.0.2",
                    "GPL-3.0-or-later",
                    "https://www.gyan.dev/ffmpeg/builds/",
                ),
                (
                    "Virtual Display Driver",
                    "MIT",
                    "https://github.com/VirtualDrivers/Virtual-Display-Driver",
                ),
                ("AirSpan", "MIT", "https://github.com/DiznyP/AirSpan"),
                (
                    crate::tr!("pyatv 프로토콜 참고"),
                    crate::tr!("MIT · Rust로 이식"),
                    "https://github.com/postlund/pyatv",
                ),
            ] {
                ui.horizontal(|ui| {
                    ui.hyperlink_to(RichText::new(name).small(), url);
                    ui.label(RichText::new(license).small().weak());
                });
            }
            egui::CollapsingHeader::new(crate::tr!("전체 라이선스·저작권 고지 보기")).show(
                ui,
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("third_party_notices")
                        .max_height(160.0)
                        .show(ui, |ui| {
                            ui.add(egui::Label::new(RichText::new(NOTICES).small()).wrap());
                        });
                },
            );
        });
        if self.snapshot_path.is_some() && std::env::args().any(|arg| arg == "--preview-info") {
            ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, root_ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let context = root_ui.ctx().clone();
        let ctx = &context;
        self.firewall.poll();
        let preview_loading =
            self.snapshot_path.is_some() && std::env::args().any(|arg| arg == "--preview-loading");
        if !preview_loading || self.snapshot_requested {
            self.events(ctx);
        }
        if self.snapshot_path.is_some()
            && std::env::args().any(|arg| arg == "--preview-components-failed")
        {
            self.components_ready = false;
            self.components_failed = true;
            self.components_status = crate::tr!("FFmpeg 다운로드 실패. 인터넷 연결과 Windows PowerShell 실행을 확인한 뒤 다시 시도하세요.").into();
        }
        if self.snapshot_path.is_some() {
            let screenshot = ctx.input(|input| {
                input.events.iter().find_map(|event| {
                    if let egui::Event::Screenshot { image, .. } = event {
                        Some(image.clone())
                    } else {
                        None
                    }
                })
            });
            if let Some(screenshot) = screenshot {
                let bytes: Vec<u8> = screenshot
                    .pixels
                    .iter()
                    .flat_map(|pixel| pixel.to_array())
                    .collect();
                if let Some(image) = image::RgbaImage::from_raw(
                    screenshot.size[0] as u32,
                    screenshot.size[1] as u32,
                    bytes,
                ) {
                    if let Some(path) = self.snapshot_path.take() {
                        if let Err(error) = image.save(path) {
                            self.error = Some(crate::tr!("화면 저장 실패: {error}", error = error));
                        }
                    }
                }
                self.closing = true;
                self.send("shutdown", json!({}));
            } else if (preview_loading
                || (self.ready
                    && !self.busy()
                    && (self.components_ready || self.components_failed)))
                && !self.snapshot_requested
            {
                // Allow modal fade/size animations to settle before visual QA.
                let since = self
                    .snapshot_ready_at
                    .get_or_insert_with(std::time::Instant::now);
                if since.elapsed() >= Duration::from_millis(400) {
                    self.snapshot_requested = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
                }
            }
        }
        if ctx.input(|input| input.viewport().close_requested())
            && !self.closed
            && self.backend.is_some()
            && self.ready
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if !self.closing {
                self.closing = true;
                self.status = crate::tr!("전송 종료와 화면 복원을 기다리는 중…").into();
                self.send("shutdown", json!({}));
            }
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(18, 14))
                    .fill(root_ui.visuals().panel_fill),
            )
            .show(root_ui, |ui| {
                ui.add_enabled_ui(!self.settings_open && !self.pair_dialog, |ui| {
                    self.ui(ui);
                });
            });
        if self.settings_open {
            let mut close = false;
            let response = egui::Modal::new(egui::Id::new("settings_modal"))
                .backdrop_color(egui::Color32::from_black_alpha(150))
                .show(ctx, |ui| {
                    ui.set_width(400.0);
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                        let title_width = ui.available_width() - 28.0 - ui.spacing().item_spacing.x;
                        ui.add_sized(
                            [title_width, 28.0],
                            egui::Label::new(
                                RichText::new(crate::tr!("설정 · 연결 · 진단"))
                                    .strong()
                                    .color(theme::MINT),
                            ),
                        );
                        if ui
                            .add_sized([28.0, 28.0], egui::Button::new("×"))
                            .on_hover_text(crate::tr!("설정 닫기"))
                            .clicked()
                        {
                            close = true;
                        }
                    });
                    ui.separator();
                    self.message_area(ui);
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                        )
                        .max_height((ctx.content_rect().height() - 184.0).max(180.0))
                        .show(ui, |ui| {
                            self.firewall
                                .show(ui, !self.streaming && !self.closing && !self.busy());
                            ui.separator();
                            self.video_settings(
                                ui,
                                self.ready && !self.busy() && !self.streaming && !self.closing,
                            );
                            ui.separator();
                            self.settings_ui(ui);
                        });
                });
            if close || response.should_close() {
                self.settings_open = false;
            }
        }
        if self.pair_dialog {
            let mut cancel = false;
            let response = egui::Modal::new(egui::Id::new("pair_modal"))
                .backdrop_color(egui::Color32::from_black_alpha(150))
                .show(ctx, |ui| {
                    ui.set_width(300.0);
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                    ui.add_sized(
                        [300.0, 28.0],
                        egui::Label::new(
                            RichText::new(crate::tr!("Apple TV PIN 인증"))
                                .strong()
                                .color(theme::MINT),
                        ),
                    );
                    ui.separator();
                    ui.label(crate::tr!("TV에 표시된 4자리 숫자를 입력하세요."));
                    let mut pin_input = pin::Input(&mut self.pin);
                    let input = ui.add_sized(
                        [300.0, 38.0],
                        egui::TextEdit::singleline(&mut pin_input)
                            .password(true)
                            .desired_width(300.0)
                            .horizontal_align(egui::Align::Center)
                            .font(FontId::proportional(22.0))
                            .margin(egui::vec2(8.0, 6.0)),
                    );
                    if !self.busy() && ui.memory(|memory| memory.focused().is_none()) {
                        input.request_focus();
                    }
                    if let Some(error) = &self.error {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                        let width = (ui.available_width() - 8.0) / 2.0;
                        if ui
                            .add_enabled(
                                !self.busy() && self.pin.len() == 4,
                                egui::Button::new((
                                    egui::Atom::grow(),
                                    crate::tr!("인증"),
                                    egui::Atom::grow(),
                                ))
                                .min_size(egui::vec2(width, 30.0)),
                            )
                            .clicked()
                        {
                            self.send("pin", json!({"pin":self.pin}));
                        }
                        if ui
                            .add_enabled(
                                !self.busy(),
                                egui::Button::new((
                                    egui::Atom::grow(),
                                    crate::tr!("취소"),
                                    egui::Atom::grow(),
                                ))
                                .min_size(egui::vec2(width, 30.0)),
                            )
                            .clicked()
                        {
                            cancel = true;
                        }
                    });
                });
            if !self.busy() && (cancel || response.should_close()) {
                self.pair_dialog = false;
                self.pin.clear();
                self.send("cancel_pair", json!({}));
                self.status = crate::tr!("PIN 인증을 취소했습니다.").into();
            }
        }
        if self.firewall.connection_dialog(ctx) {
            self.settings_open = true;
            self.firewall.refresh();
        }
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

fn main() -> eframe::Result {
    if let Some(code) = firewall::helper() {
        std::process::exit(code);
    }
    let saved = preferences::path().and_then(|path| preferences::load(&path));
    let language = std::env::args()
        .skip_while(|arg| arg != "--language")
        .nth(1)
        .as_deref()
        .and_then(i18n::Language::from_code)
        .unwrap_or_else(|| saved.as_ref().map(|p| p.language).unwrap_or_default());
    i18n::set_language(language);
    if let Some(code) = engine::components::run_if_requested() {
        std::process::exit(code);
    }
    if let Some(code) = engine::diagnostic::run_if_requested() {
        std::process::exit(code);
    }
    if let Some(code) = engine::driver::helper() {
        std::process::exit(code);
    }
    let Some(_instance) = instance::acquire() else {
        return Ok(());
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_TITLE)
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!(concat!(
                    env!("OUT_DIR"),
                    "/airwind-window-icon.png"
                )))
                .expect("Embedded AirWind icon"),
            )
            .with_inner_size([460.0, 518.0])
            .with_min_inner_size([460.0, 518.0])
            .with_app_id("AirWind.Native"),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "AirWind",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, saved)))),
    )
}
