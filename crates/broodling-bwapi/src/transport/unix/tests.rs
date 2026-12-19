use super::*;
use crate::wire::{CLIENT_VERSION, Command, UnitCommand, game_command_kind};
use std::io::{Read, Write};
use std::thread;

fn client_roundtrip(
    shm_path: PathBuf,
    sock_path: PathBuf,
    expected_frame: i32,
    expected_self: i32,
    send_cmd: UnitCommand,
    chat: &str,
) {
    let mut stream = UnixStream::connect(&sock_path).expect("client connects to Unix socket");

    // 1. Wait for initial MenuFrame snapshot marker (2).
    let mut marker = [0u8; 1];
    stream.read_exact(&mut marker).expect("read menu marker");
    assert_eq!(marker[0], SERVER_SNAPSHOT);

    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&shm_path)
        .expect("open shm file");
    let map = Mmap::map_file(file, size_of::<GameData>()).expect("mmap GameData");
    // SAFETY: `map` maps `size_of::<GameData>()` bytes created by `UnixServer`.
    let version =
        unsafe { ptr::read_volatile(&raw const (*map.as_ptr::<GameData>()).client_version) };
    assert_eq!(version, CLIENT_VERSION);

    // 2. Acknowledge MenuFrame -> request MatchStart / frame.
    stream.write_all(&[CLIENT_REQUEST]).expect("send menu ack");
    stream.read_exact(&mut marker).expect("read frame marker");
    assert_eq!(marker[0], SERVER_SNAPSHOT);

    // SAFETY: server is blocked waiting on our request byte while we inspect and populate inbound.
    unsafe {
        let data = &mut *map.as_ptr::<GameData>();
        assert_eq!(data.frame_count, expected_frame);
        assert_eq!(data.self_, expected_self);
        data.unit_commands[0] = send_cmd;
        data.unit_command_count = 1;
        data.strings[0][..chat.len()].copy_from_slice(chat.as_bytes());
        data.strings[0][chat.len()] = 0;
        data.string_count = 1;
        data.commands[0] = Command {
            kind: game_command_kind::SEND_TEXT,
            value1: 0,
            value2: 0,
        };
        data.command_count = 1;
    }

    // 3. Submit inbound commands and disconnect.
    stream.write_all(&[CLIENT_REQUEST]).expect("send frame req");
}

#[test]
fn two_unix_servers_in_one_process_exchange_frames_and_clean_up() {
    let mut s1 = UnixServer::new(Some("unix_test_a")).expect("server 1");
    let mut s2 = UnixServer::new(Some("unix_test_b")).expect("server 2");
    assert_ne!(s1.server_id(), s2.server_id());

    let (shm1, sock1, _) = s1.endpoint_paths();
    let (shm2, sock2, _) = s2.endpoint_paths();
    let (shm1, sock1) = (shm1.to_path_buf(), sock1.to_path_buf());
    let (shm2, sock2) = (shm2.to_path_buf(), sock2.to_path_buf());

    let cmd1 = UnitCommand {
        kind: 10,
        unit_index: 3,
        target_index: -1,
        x: 120,
        y: 240,
        extra: 0,
    };
    let cmd2 = UnitCommand {
        kind: 14,
        unit_index: 7,
        target_index: 9,
        x: 0,
        y: 0,
        extra: 0,
    };

    let t1 = thread::spawn({
        let (shm, sock) = (shm1.clone(), sock1.clone());
        move || client_roundtrip(shm, sock, 42, 0, cmd1, "glhf")
    });
    let t2 = thread::spawn({
        let (shm, sock) = (shm2.clone(), sock2.clone());
        move || client_roundtrip(shm, sock, 42, 1, cmd2, "gg")
    });

    assert!(
        s1.wait_connect(Duration::from_secs(5), |d| d.is_in_game = 0)
            .expect("s1 connect")
    );
    assert!(
        s2.wait_connect(Duration::from_secs(5), |d| d.is_in_game = 0)
            .expect("s2 connect")
    );

    assert_eq!(
        s1.wait_request(Duration::from_secs(5)).expect("s1 ack"),
        WaitStatus::Ready
    );
    assert_eq!(
        s2.wait_request(Duration::from_secs(5)).expect("s2 ack"),
        WaitStatus::Ready
    );

    {
        let d1 = s1.game_data_mut();
        d1.is_in_game = 1;
        d1.frame_count = 42;
        d1.self_ = 0;
        let d2 = s2.game_data_mut();
        d2.is_in_game = 1;
        d2.frame_count = 42;
        d2.self_ = 1;
    }
    assert!(s1.publish_snapshot(Duration::from_secs(5)).expect("s1 pub"));
    assert!(s2.publish_snapshot(Duration::from_secs(5)).expect("s2 pub"));

    assert_eq!(
        s1.wait_request(Duration::from_secs(5)).expect("s1 req"),
        WaitStatus::Ready
    );
    assert_eq!(
        s2.wait_request(Duration::from_secs(5)).expect("s2 req"),
        WaitStatus::Ready
    );

    let b1 = s1.take_inbound().expect("s1 valid inbound");
    let b2 = s2.take_inbound().expect("s2 valid inbound");
    assert_eq!(b1.unit_commands.len(), 1);
    assert_eq!(b1.unit_commands[0].x, 120);
    assert_eq!(b1.messages, vec!["glhf"]);
    assert_eq!(b2.unit_commands.len(), 1);
    assert_eq!(b2.unit_commands[0].target_index, 9);
    assert_eq!(b2.messages, vec!["gg"]);

    t1.join().expect("client 1 exited cleanly");
    t2.join().expect("client 2 exited cleanly");

    // Client disconnected -> wait_request detects EOF cleanly.
    assert_eq!(
        s1.wait_request(Duration::from_secs(2)).expect("s1 eof"),
        WaitStatus::Disconnected
    );

    drop(s1);
    drop(s2);
    assert!(!shm1.exists(), "shm1 removed on drop");
    assert!(!sock1.exists(), "sock1 removed on drop");
    assert!(!shm2.exists(), "shm2 removed on drop");
    assert!(!sock2.exists(), "sock2 removed on drop");
}

#[test]
fn unix_server_rejects_invalid_request_byte_and_handles_timeout() {
    let mut server = UnixServer::new(Some("unix_test_err")).expect("server");
    let (_, sock_path, _) = server.endpoint_paths();
    let sock_path = sock_path.to_path_buf();

    // No client yet -> wait_connect times out cleanly.
    assert!(
        !server
            .wait_connect(Duration::from_millis(40), |_| {})
            .expect("timeout ok")
    );

    let client = thread::spawn(move || {
        let mut stream = UnixStream::connect(&sock_path).expect("connect");
        let mut marker = [0u8; 1];
        stream.read_exact(&mut marker).expect("read menu");
        // Stall briefly so server hits Timeout first, then send an invalid byte (99).
        thread::sleep(Duration::from_millis(80));
        stream.write_all(&[99u8]).expect("write invalid byte");
    });

    assert!(
        server
            .wait_connect(Duration::from_secs(2), |_| {})
            .expect("connect ok")
    );
    assert_eq!(
        server
            .wait_request(Duration::from_millis(20))
            .expect("timeout status"),
        WaitStatus::Timeout
    );
    assert_eq!(
        server
            .wait_request(Duration::from_secs(2))
            .expect("invalid byte status"),
        WaitStatus::Disconnected
    );
    client.join().expect("client thread finished");
}

#[test]
fn ensure_private_dir_rejects_symlinks_and_loose_permissions() {
    use std::os::unix::fs::symlink;

    let base = std::env::temp_dir().join(format!("broodling-dir-check-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    DirBuilder::new().mode(0o700).create(&base).unwrap();

    // Symlink to a real 0700 directory must be rejected.
    let target = base.join("real");
    DirBuilder::new().mode(0o700).create(&target).unwrap();
    let link = base.join("link");
    symlink(&target, &link).unwrap();
    let err = ensure_private_dir(&link).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);

    // Pre-existing world-accessible directory must be rejected AND its mode left untouched.
    let loose = base.join("loose");
    DirBuilder::new().mode(0o755).create(&loose).unwrap();
    fs::set_permissions(&loose, Permissions::from_mode(0o755)).unwrap();
    let err = ensure_private_dir(&loose).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(fs::symlink_metadata(&loose).unwrap().mode() & 0o777, 0o755);

    let _ = fs::remove_dir_all(&base);
}
