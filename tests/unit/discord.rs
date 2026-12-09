//! Checks Flower's activity payload and Discord frame handling without an account.

use std::os::windows::io::FromRawHandle;

use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX},
    System::Pipes::{CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS},
};

use super::{
    Activity, Connection, FILE_UPDATE_INTERVAL, FRAME, File, Instant, Language, MAX_DETAILS_BYTES,
    OpenOptions, OsStr, Presence, io, json, mpsc, ptr, thread,
};

#[test]
fn shares_a_localized_button_to_the_public_flower_repository() {
    for (language, label) in [
        (Language::English, "View on GitHub"),
        (Language::Spanish, "Ver en GitHub"),
    ] {
        let activity = Activity {
            language,
            file_name: None,
        };
        assert_eq!(
            activity.payload(123)["buttons"],
            json!([{ "label": label, "url": "https://github.com/diegodev-22/flower" }])
        );
    }
}

#[test]
fn shares_the_discord_hosted_flower_icon_as_a_url_for_media_proxying() {
    let activity = Activity {
        language: Language::English,
        file_name: None,
    };
    assert_eq!(
        activity.payload(123)["assets"],
        json!({
            "large_image": "https://cdn.discordapp.com/app-assets/1580299982831886440/1580304601813352568.png",
            "large_text": "Flower",
        })
    );
}

#[test]
fn describes_the_active_file_in_the_selected_language_and_bounds_long_names() {
    let mut activity = Activity {
        language: Language::Spanish,
        file_name: None,
    };
    assert_eq!(activity.details(), "Usando Flower");
    activity.file_name = Some("capítulo.md".into());
    assert_eq!(activity.details(), "Editando capítulo.md");
    activity.file_name = Some(format!("{}.rs", "é".repeat(200)).into());
    let details = activity.details();
    assert!(details.starts_with("Editando é"));
    assert!(details.ends_with('…'));
    assert!(details.len() <= MAX_DETAILS_BYTES);
}

#[test]
fn coalesces_tab_changes_and_removes_shared_file_names_without_waiting() {
    let now = Instant::now();
    let language = Some(Language::Spanish);
    let (sender, updates) = mpsc::channel();
    let mut presence = Presence::default();
    presence.worker = Some((sender, thread::spawn(|| {})));

    presence.update(language, Some(OsStr::new("first.rs")), now);
    assert_eq!(
        updates.try_recv().unwrap().unwrap().details(),
        "Editando first.rs"
    );
    presence.update(language, Some(OsStr::new("second.rs")), now);
    assert!(updates.try_recv().is_err());
    let later = now + FILE_UPDATE_INTERVAL;
    presence.update(language, Some(OsStr::new("third.rs")), later);
    assert_eq!(
        updates.try_recv().unwrap().unwrap().details(),
        "Editando third.rs"
    );

    presence.update(language, None, later);
    assert_eq!(
        updates.try_recv().unwrap().unwrap().details(),
        "Usando Flower"
    );
    presence.update(None, None, later);
    assert!(updates.try_recv().unwrap().is_none());
}

#[test]
fn distinguishes_an_idle_discord_pipe_from_a_disconnected_one() -> io::Result<()> {
    let name = format!(r"\\.\pipe\flower-discord-test-{}", std::process::id());
    let wide_name: Vec<_> = name.encode_utf16().chain([0]).collect();
    // SAFETY: The pipe name is nul-terminated and no security attributes
    // are supplied. A successful handle is immediately owned by `File`.
    let handle = unsafe {
        CreateNamedPipeW(
            wide_name.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_REJECT_REMOTE_CLIENTS,
            1,
            4096,
            4096,
            0,
            ptr::null(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: The live pipe handle is owned exclusively by this test.
    let mut server = Connection::new(unsafe { File::from_raw_handle(handle) })?;
    let mut client = Connection::new(OpenOptions::new().read(true).write(true).open(name)?)?;
    assert!(client.poll()?.is_none());

    let reply = json!({ "evt": "READY" });
    server.send_json(FRAME, &reply)?;
    client.wait_for(|message| message == &reply)?;
    assert!(client.poll()?.is_none());

    drop(server);
    assert!(client.poll().is_err());
    Ok(())
}
