use super::*;
use crate::wire::CLIENT_VERSION;

const GENERIC_READ: Dword = 0x8000_0000;
const GENERIC_WRITE: Dword = 0x4000_0000;
const OPEN_EXISTING: Dword = 3;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileA(
        lp_file_name: *const i8,
        dw_desired_access: Dword,
        dw_share_mode: Dword,
        lp_security_attributes: *mut c_void,
        dw_creation_disposition: Dword,
        dw_flags_and_attributes: Dword,
        h_template_file: Handle,
    ) -> Handle;
}

struct TestClient {
    pipe: Handle,
    data_handle: Handle,
    data: NonNull<GameData>,
}

impl TestClient {
    fn connect(server_id: u32) -> io::Result<Self> {
        let pipe_name = CString::new(format!(r"\\.\pipe\bwapi_pipe_{server_id}")).unwrap();
        let data_name = CString::new(format!("Local\\bwapi_shared_memory_{server_id}")).unwrap();
        let pipe = unsafe {
            CreateFileA(
                pipe_name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                ptr::null_mut(),
                OPEN_EXISTING,
                0,
                ptr::null_mut(),
            )
        };
        if pipe == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let data_handle =
            unsafe { OpenFileMappingA(FILE_MAP_READ | FILE_MAP_WRITE, FALSE, data_name.as_ptr()) };
        if data_handle.is_null() {
            let err = io::Error::last_os_error();
            unsafe { CloseHandle(pipe) };
            return Err(err);
        }
        let view = unsafe {
            MapViewOfFile(
                data_handle,
                FILE_MAP_READ | FILE_MAP_WRITE,
                0,
                0,
                size_of::<GameData>(),
            )
        };
        let Some(data) = NonNull::new(view.cast::<GameData>()) else {
            let err = io::Error::last_os_error();
            unsafe {
                CloseHandle(data_handle);
                CloseHandle(pipe);
            }
            return Err(err);
        };
        Ok(Self {
            pipe,
            data_handle,
            data,
        })
    }

    fn data(&self) -> &GameData {
        unsafe { self.data.as_ref() }
    }

    fn read_snapshot(&self) -> io::Result<i32> {
        let mut bytes = [0u8; 4];
        let mut read = 0;
        let ok = unsafe {
            ReadFile(
                self.pipe,
                bytes.as_mut_ptr().cast(),
                4,
                &mut read,
                ptr::null_mut(),
            )
        };
        if ok == FALSE || read != 4 {
            return Err(io::Error::last_os_error());
        }
        Ok(i32::from_le_bytes(bytes))
    }

    fn send_request(&self, payload: &[u8]) -> io::Result<()> {
        let mut written = 0;
        let ok = unsafe {
            WriteFile(
                self.pipe,
                payload.as_ptr().cast(),
                payload.len() as Dword,
                &mut written,
                ptr::null_mut(),
            )
        };
        if ok == FALSE || written != payload.len() as Dword {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

impl Drop for TestClient {
    fn drop(&mut self) {
        unsafe {
            UnmapViewOfFile(self.data.as_ptr().cast());
            CloseHandle(self.data_handle);
            CloseHandle(self.pipe);
        }
    }
}

#[test]
fn two_servers_in_one_process_exchange_frames_concurrently() {
    let mut s0 = WindowsServer::new(Some("broodling-test-s0")).unwrap();
    let mut s1 = WindowsServer::new(Some("broodling-test-s1")).unwrap();
    assert_ne!(s0.server_id(), s1.server_id());

    let id0 = s0.server_id();
    let id1 = s1.server_id();

    let t0 = std::thread::spawn(move || {
        let c = TestClient::connect(id0).unwrap();
        assert_eq!(c.data().client_version, CLIENT_VERSION);
        assert_eq!(c.read_snapshot().unwrap(), SERVER_SNAPSHOT);
        assert_eq!(c.data().frame_count, 0);
        // Native 4-byte request
        c.send_request(&CLIENT_REQUEST.to_le_bytes()).unwrap();
        assert_eq!(c.read_snapshot().unwrap(), SERVER_SNAPSHOT);
        assert_eq!(c.data().frame_count, 1);
    });

    let t1 = std::thread::spawn(move || {
        let c = TestClient::connect(id1).unwrap();
        assert_eq!(c.data().client_version, CLIENT_VERSION);
        assert_eq!(c.read_snapshot().unwrap(), SERVER_SNAPSHOT);
        assert_eq!(c.data().frame_count, 0);
        // JBWAPI 1-byte request
        c.send_request(&[CLIENT_REQUEST as u8]).unwrap();
        assert_eq!(c.read_snapshot().unwrap(), SERVER_SNAPSHOT);
        assert_eq!(c.data().frame_count, 1);
    });

    assert!(
        s0.wait_connect(Duration::from_secs(5), |d| d.frame_count = 0)
            .unwrap()
    );
    assert!(
        s1.wait_connect(Duration::from_secs(5), |d| d.frame_count = 0)
            .unwrap()
    );
    assert_eq!(
        s0.wait_request(Duration::from_secs(5)).unwrap(),
        WaitStatus::Ready
    );
    assert_eq!(
        s1.wait_request(Duration::from_secs(5)).unwrap(),
        WaitStatus::Ready
    );
    s0.game_data_mut().frame_count = 1;
    s1.game_data_mut().frame_count = 1;
    assert!(s0.publish_snapshot(Duration::from_secs(5)).unwrap());
    assert!(s1.publish_snapshot(Duration::from_secs(5)).unwrap());

    t0.join().unwrap();
    t1.join().unwrap();
}
