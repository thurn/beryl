//! Every app request and host input has a home in the shipped desktop app. Keep these
//! matches exhaustive so a new variant requires a decision about the C interface.

use app_client::Input;
use app_client::command::Request;
use kit_ui::input::{Input as Device, Lifecycle, TextChange};

#[derive(Debug, PartialEq, Eq)]
enum HandledBy {
    Interface(&'static str),
    Library(&'static str),
    DeveloperHost(&'static str),
}

use HandledBy::{DeveloperHost, Interface, Library};

fn request(request: &Request) -> HandledBy {
    match request {
        Request::BeginTextEntry { .. } => Interface("BERYL_REQUEST_BEGIN_TEXT_ENTRY"),
        Request::EndTextEntry => Interface("BERYL_REQUEST_END_TEXT_ENTRY"),
        Request::Copy(_) => Interface("BERYL_REQUEST_COPY"),
        Request::Paste => Interface("BERYL_REQUEST_PASTE"),
        Request::Share { .. } => Interface("BERYL_REQUEST_SHARE"),
        Request::Haptic(_) => Interface("BERYL_REQUEST_HAPTIC"),
        Request::OpenUrl(_) => Interface("BERYL_REQUEST_OPEN_URL"),
        Request::Quit => Interface("BERYL_REQUEST_QUIT"),
        Request::SwapLibrary(_) => Interface("BERYL_REQUEST_SWAP"),
        Request::Reload => Interface("BERYL_REQUEST_RELOAD"),
        Request::ExportBugs | Request::FreezeFrame | Request::SaveBug { .. } => {
            Library("The feed exports reports and the native surface captures frames.")
        }
        Request::SaveSettings(_) => Library(
            "The feed saves settings. The host reads window changes through beryl_client_window_settings and gives the library the actual fullscreen state through beryl_client_frame_window.",
        ),
        Request::Music(_) | Request::Audio { .. } => Library("The feed owns audio."),
        Request::Replay { .. } => DeveloperHost("Switching recordings is a testing screen tool."),
    }
}

fn input(input: &Input) -> HandledBy {
    match input {
        Input::Device(device) => device_input(device),
        Input::Data(_) | Input::DataError(_) => {
            DeveloperHost("Hot editing tuning data is a development tool.")
        }
        Input::Recordings(_) => DeveloperHost("The testing screen lists available recordings."),
        Input::Failure(_)
        | Input::Settings(_)
        | Input::Telemetry(_)
        | Input::Stories(_)
        | Input::BugSaved(_)
        | Input::ReportReceipts(_)
        | Input::Calibrated { .. }
        | Input::Nudge => Library("The library supplies the app's data and services."),
        Input::Update(_)
        | Input::Cards(_)
        | Input::Reply(_)
        | Input::Lobby(_)
        | Input::TableError(_)
        | Input::VersionMismatch(_)
        | Input::UpdateCheck(_)
        | Input::Agents(_)
        | Input::GameStopped(_)
        | Input::GameStarted { .. }
        | Input::AiMove { .. } => Library("The session and updater run in the library."),
    }
}

fn device_input(device: &Device) -> HandledBy {
    match device {
        Device::Surface { .. } => Interface("beryl_client_surface_window"),
        Device::Pointer(_) => Interface("beryl_client_pointer and beryl_client_pointer_wheel"),
        Device::Key(_) => Interface("beryl_client_key"),
        Device::Pad(_) => Interface("beryl_client_pad"),
        Device::Nav(_) => Library("The library maps keys and controller events to navigation."),
        Device::Text(change) => match change {
            TextChange::Replace(_) => Interface("beryl_client_text"),
            TextChange::Insert(_) => Interface("beryl_client_text_insert"),
            TextChange::Preedit(_) => Interface("beryl_client_text_preedit"),
        },
        Device::Paste(_) => Interface("beryl_client_paste"),
        Device::Lifecycle(lifecycle) => match lifecycle {
            Lifecycle::Suspended => Interface("beryl_client_lifecycle / BERYL_SUSPENDED"),
            Lifecycle::Resumed => Interface("beryl_client_lifecycle / BERYL_RESUMED"),
            Lifecycle::LowMemory => Interface("beryl_client_lifecycle / BERYL_LOW_MEMORY"),
            Lifecycle::Focused(focused) => Interface(if *focused {
                "beryl_client_lifecycle / BERYL_FOCUSED"
            } else {
                "beryl_client_lifecycle / BERYL_UNFOCUSED"
            }),
        },
        Device::Fullscreen(_) => Interface("beryl_client_fullscreen"),
        Device::WindowSize { .. } => Interface("beryl_client_window_size"),
        Device::ReduceMotion(_) => Interface("beryl_client_reduce_motion"),
        Device::Language(_) => {
            Interface("beryl_client_new_with_language and beryl_client_language")
        }
        Device::Assets(_) => Library("The native surface owns the renderer and asset workers."),
        Device::Platform { .. } => Library("The library knows the operating system it runs on."),
        Device::Tier(_) => Library("The library chooses the tier from settings and its GPU probe."),
    }
}

#[test]
fn requests_and_inputs_have_a_host_route() {
    let header = include_str!("../../include/beryl_client.h");
    assert_eq!(request(&Request::Reload), Interface("BERYL_REQUEST_RELOAD"));
    for device in [
        Device::Lifecycle(Lifecycle::Focused(false)),
        Device::Fullscreen(true),
        Device::ReduceMotion(true),
    ] {
        let Interface(route) = input(&Input::Device(device)) else {
            panic!("this input comes from the host");
        };
        assert!(
            route.split(" / ").all(|name| header.contains(name)),
            "{route}"
        );
    }
}
