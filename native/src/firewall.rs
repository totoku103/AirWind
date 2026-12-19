//! Manage only this executable's own local-subnet UDP rule. The UI stays unelevated.
use crate::{engine::display::wide, i18n::language};
use eframe::egui;
use sha2::{Digest, Sha256};
use std::thread::JoinHandle;
use windows::{
    Win32::{
        Foundation::{VARIANT_FALSE, VARIANT_TRUE},
        NetworkManagement::WindowsFirewall::*,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
    },
    core::{BSTR, Result},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError, WAIT_OBJECT_0},
    System::Threading::{GetExitCodeProcess, WaitForSingleObject},
    UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
};

#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    Missing,
    Allowed,
    Conflict,
    Unknown,
}
#[derive(Clone, Copy, PartialEq)]
enum Action {
    Check,
    Allow,
    Remove,
}

fn rule_name(path: &str) -> String {
    let digest = Sha256::digest(path.to_lowercase().as_bytes());
    format!("AirWind UDP LocalSubnet [{}]", hex::encode(&digest[..12]))
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

fn inspect(rules: &INetFwRules, name: &BSTR, path: &str) -> Result<State> {
    // No matching rule is different from an inaccessible policy store.
    unsafe {
        let rule = match rules.Item(name) {
            Ok(rule) => rule,
            Err(e) if e.code().0 as u32 == 0x80070002 => return Ok(State::Missing),
            Err(e) => return Err(e),
        };
        let matches = rule.ApplicationName()?.to_string().to_lowercase() == path.to_lowercase()
            && rule.Protocol()? == NET_FW_IP_PROTOCOL_UDP.0
            && rule.Direction()? == NET_FW_RULE_DIR_IN
            && rule.Action()? == NET_FW_ACTION_ALLOW
            && rule
                .RemoteAddresses()?
                .to_string()
                .eq_ignore_ascii_case("LocalSubnet")
            && rule.Profiles()? & 7 == 7
            && rule.Enabled()? == VARIANT_TRUE
            && rule.EdgeTraversal()? == VARIANT_FALSE;
        Ok(if matches {
            State::Allowed
        } else {
            State::Conflict
        })
    }
}

fn policy(action: Action) -> Result<State> {
    let Ok(path) = std::env::current_exe() else {
        return Ok(State::Unknown);
    };
    let Some(path) = path.to_str() else {
        return Ok(State::Unknown);
    };
    let name = BSTR::from(rule_name(path).as_str());
    // Always on a fresh worker thread or in the short-lived admin helper.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _apartment = Apartment;
        let policy: INetFwPolicy2 = CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER)?;
        let rules = policy.Rules()?;
        let before = inspect(&rules, &name, path)?;
        match (action, before) {
            (Action::Allow, State::Missing) => {
                let rule: INetFwRule = CoCreateInstance(&NetFwRule, None, CLSCTX_INPROC_SERVER)?;
                rule.SetName(&name)?;
                rule.SetApplicationName(&BSTR::from(path))?;
                rule.SetProtocol(NET_FW_IP_PROTOCOL_UDP.0)?;
                rule.SetDirection(NET_FW_RULE_DIR_IN)?;
                rule.SetRemoteAddresses(&BSTR::from("LocalSubnet"))?;
                rule.SetProfiles(NET_FW_PROFILE2_ALL.0)?;
                rule.SetEdgeTraversal(VARIANT_FALSE)?;
                rule.SetAction(NET_FW_ACTION_ALLOW)?;
                rule.SetEnabled(VARIANT_TRUE)?;
                rules.Add(&rule)?;
            }
            (Action::Remove, State::Allowed) => rules.Remove(&name)?,
            _ => return Ok(before),
        }
        inspect(&rules, &name, path)
    }
}

const ALLOW: &str = "--allow-airwind-udp";
const REMOVE: &str = "--remove-airwind-udp";
pub fn helper() -> Option<i32> {
    let (action, expected) = match std::env::args().nth(1)?.as_str() {
        ALLOW => (Action::Allow, State::Allowed),
        REMOVE => (Action::Remove, State::Missing),
        _ => return None,
    };
    Some(if policy(action).is_ok_and(|s| s == expected) {
        0
    } else {
        1
    })
}

#[derive(Clone, Copy)]
enum Outcome {
    Cancelled,
    Failed,
    Added,
    Removed,
}
fn elevate(action: Action) -> Outcome {
    let Ok(path) = std::env::current_exe() else {
        return Outcome::Failed;
    };
    let file = wide(&path.to_string_lossy());
    let verb = wide("runas");
    let args = wide(match action {
        Action::Allow => ALLOW,
        Action::Remove => REMOVE,
        Action::Check => return Outcome::Failed,
    });
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: verb.as_ptr(),
        lpFile: file.as_ptr(),
        lpParameters: args.as_ptr(),
        ..Default::default()
    };
    unsafe {
        if ShellExecuteExW(&mut info) == 0 {
            return if GetLastError() == ERROR_CANCELLED {
                Outcome::Cancelled
            } else {
                Outcome::Failed
            };
        }
        let mut code = 1;
        let ok = WaitForSingleObject(info.hProcess, 60000) == WAIT_OBJECT_0
            && GetExitCodeProcess(info.hProcess, &mut code) != 0
            && code == 0;
        CloseHandle(info.hProcess);
        if !ok {
            Outcome::Failed
        } else if action == Action::Allow {
            Outcome::Added
        } else {
            Outcome::Removed
        }
    }
}

use crate::engine::session::connection_error;

pub struct Panel {
    connection_failure: Option<String>,
    state: State,
    task: Option<JoinHandle<(State, Option<Outcome>)>>,
    outcome: Option<Outcome>,
}
impl Panel {
    pub fn new() -> Self {
        let mut panel = Self {
            connection_failure: None,
            state: State::Unknown,
            task: None,
            outcome: None,
        };
        panel.refresh();
        panel
    }
    fn start(&mut self, action: Action) {
        if self.task.is_some() {
            return;
        }
        self.outcome = None;
        self.task = Some(std::thread::spawn(move || {
            let outcome = (action != Action::Check).then(|| elevate(action));
            (policy(Action::Check).unwrap_or(State::Unknown), outcome)
        }));
    }
    pub fn refresh(&mut self) {
        self.start(Action::Check)
    }
    pub fn poll(&mut self) {
        if self.task.as_ref().is_some_and(|t| t.is_finished()) {
            if let Some(t) = self.task.take() {
                (self.state, self.outcome) =
                    t.join().unwrap_or((State::Unknown, Some(Outcome::Failed)));
            }
        }
    }
    pub fn needs_attention(&self) -> bool {
        self.task.is_none() && self.state != State::Allowed
    }

    pub fn on_error(&mut self, message: &str) {
        if connection_error(message) {
            self.connection_failure = Some(message.to_owned());
            self.refresh();
        }
    }

    pub fn connection_dialog(&mut self, ctx: &egui::Context) -> bool {
        let Some(error) = self.connection_failure.as_deref() else {
            return false;
        };
        let lang = language();
        let mut open = false;
        let mut close = false;
        let response = egui::Modal::new(egui::Id::new("connection_failure")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 56.).clamp(200., 350.));
            ui.spacing_mut().item_spacing.y = 10.;
            ui.heading(lang.select("Apple TV 연결 문제", "Apple TV connection issue"));
            ui.colored_label(ui.visuals().error_fg_color, error);
            if self.task.is_some() {
                ui.label(lang.select("방화벽 규칙 확인 중…", "Checking the firewall rule…"));
            } else {
                ui.label(match self.state {
                    State::Missing => lang.select(
                        "현재 실행 파일에 UDP 허용 규칙이 없어 방화벽이 연결을 막을 수 있습니다. 신뢰하는 네트워크에서만 방화벽 설정 → UDP 허용(관리자)을 누른 뒤 다시 시도하세요.",
                        "No UDP rule was found for this copy of AirWind. The firewall may be blocking the connection. On a trusted network, open Firewall setup, allow UDP as administrator and retry."),
                    State::Allowed => lang.select(
                        "이 앱의 UDP 허용 규칙은 등록돼 있습니다. VPN이나 다른 방화벽이 연결을 차단하는지 확인하세요.",
                        "The UDP rule is installed. Check whether a VPN or another firewall is blocking the connection."),
                    State::Conflict => lang.select(
                        "기존 방화벽 규칙이 이 앱의 설정과 다릅니다. 방화벽 설정에서 규칙을 확인하세요.",
                        "The existing firewall rule differs from the expected settings. Review it in Firewall setup."),
                    State::Unknown => lang.select(
                        "방화벽 규칙을 확인하지 못했습니다. 방화벽 설정에서 새로고침을 눌러 주세요.",
                        "Could not check the firewall rule. Open Firewall setup and select Refresh."),
                });
            }
            ui.label(lang.select("PC와 Apple TV가 같은 네트워크에 있고 TV에서 AirPlay가 켜져 있는지 확인하세요.",
                "Check that the PC and Apple TV are on the same network and AirPlay is enabled on the TV."));
            ui.horizontal(|ui| {
                open = ui.button(lang.select("방화벽 설정", "Firewall setup")).clicked();
                close = ui.button(lang.select("닫기", "Close")).clicked();
            });
        });
        if open || close || response.should_close() {
            self.connection_failure = None;
        }
        open
    }

    pub fn show(&mut self, ui: &mut egui::Ui, enabled: bool) {
        let lang = language();
        let busy = self.task.is_some();
        ui.horizontal(|ui| {
            ui.strong(lang.select("방화벽", "Firewall"));
            let label = if busy {
                lang.select("처리 중…", "Working…")
            } else {
                match self.state {
                    State::Allowed => lang.select("규칙 등록됨", "Rule installed"),
                    State::Missing => lang.select("규칙 없음", "No rule"),
                    State::Conflict => lang.select("기존 규칙 확인 필요", "Rule conflict"),
                    State::Unknown => lang.select("확인 실패", "Check failed"),
                }
            };
            ui.label(label);
            if ui
                .add_enabled(!busy, egui::Button::new(lang.select("새로고침", "Refresh")))
                .clicked()
            {
                self.refresh();
            }
        });
        ui.small(lang.select("현재 AirWind 실행 파일에만 적용됩니다. 공용·개인·도메인 네트워크에서 같은 서브넷의 UDP 수신을 허용합니다.","Only this AirWind executable can receive UDP from the local subnet on public, private and domain networks."));
        let op = match self.state {
            State::Missing => Some((
                Action::Allow,
                lang.select("UDP 허용 (관리자)", "Allow UDP (admin)"),
            )),
            State::Allowed => Some((
                Action::Remove,
                lang.select("규칙 제거 (관리자)", "Remove rule (admin)"),
            )),
            _ => None,
        };
        if let Some((action, label)) = op {
            if ui
                .add_enabled(enabled && !busy, egui::Button::new(label))
                .clicked()
            {
                self.start(action);
            }
        }
        if let Some(outcome) = self.outcome {
            ui.small(match outcome {
                Outcome::Failed => lang.select(
                    "변경 실패. 관리자 권한과 정책을 확인하세요.",
                    "Change failed. Check permissions and policy.",
                ),
                Outcome::Cancelled => lang.select("변경을 취소했습니다.", "Change cancelled."),
                Outcome::Added => lang.select("규칙을 등록했습니다.", "Rule added."),
                Outcome::Removed => lang.select("규칙을 제거했습니다.", "Rule removed."),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn connection_errors_in_both_languages() {
        assert!(connection_error("TV SETUP 응답 시간이 초과되었습니다."));
        assert!(connection_error("TV POST response timed out."));
        assert!(connection_error("TV 영상 연결 실패"));
        assert!(connection_error("The TV connection was lost."));
        assert!(!connection_error("TV 응답 크기 초과"));
        assert!(!connection_error("PIN 인증 실패"));
        assert!(!connection_error("FFmpeg download failed"));
    }
    #[test]
    fn rule_identity_is_path_specific() {
        assert_eq!(rule_name("C:/AirWind.exe"), rule_name("c:/airwind.exe"));
        assert_ne!(rule_name("C:/AirWind.exe"), rule_name("D:/AirWind.exe"));
    }
    #[test]
    fn read_firewall_without_changes() {
        assert_ne!(policy(Action::Check).unwrap(), State::Unknown);
    }
}
