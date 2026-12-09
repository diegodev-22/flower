//! Checks Flower's activity payload and Discord frame handling without an account.

use std::os::windows::io::FromRawHandle;

use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX},
    System::Pipes::{CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS},
};

use super::{Connection, FRAME, File, Language, OpenOptions, activity, io, json, ptr};

#[test]
fn shares_a_localized_button_to_the_public_flower_repository() {
    for (language, label) in [
        (Language::English, "View on GitHub"),
        (Language::Spanish, "Ver en GitHub"),
    ] {
        assert_eq!(
            activity(language, 123)["buttons"],
            json!([{ "label": label, "url": "https://github.com/diegodev-22/flower" }])
        );
    }
}

#[test]
fn shares_the_discord_hosted_flower_icon_as_a_url_for_media_proxying() {
    assert_eq!(
        activity(Language::English, 123)["assets"],
        json!({
            "large_image": "https://cdn.discordapp.com/app-assets/1580299982831886440/1580304601813352568.png",
            "large_text": "Flower",
        })
    );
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
