//! In-process Wayland wire tests, over private socket pairs only. No actual
//! compositor socket, GPU, seat, authentication, or global in shipped code.
//! Encode only the few core and ext-session-lock v1 messages used here.
use super::*;
use crate::state::ClientState;
use smithay::reexports::wayland_server::Display;
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    os::unix::net::UnixStream,
    sync::Arc,
    time::{Duration, Instant},
};

// Registry object ID and each global's (name, version).
type Registry = (u32, BTreeMap<String, (u32, u32)>);

struct Harness {
    display: Display<Atelier>,
    state: Atelier,
}
impl Harness {
    fn new() -> Self {
        let display = Display::new().unwrap();
        let mut state = Atelier::new_for_output(
            &display.handle(),
            Default::default(),
            "LOCK-TEST-1",
            "Private test output",
        )
        .unwrap();
        state.resize(64, 48);
        // Only this cfg(test) module can register the experimental global.
        display
            .handle()
            .create_global::<Atelier, ExtSessionLockManagerV1, _>(1, ());
        Self { display, state }
    }
    fn client(&mut self) -> Wire {
        self.client_with_handle().0
    }
    fn client_with_handle(&mut self) -> (Wire, smithay::reexports::wayland_server::Client) {
        let (server, client) = UnixStream::pair().unwrap();
        client.set_nonblocking(true).unwrap();
        let handle = self
            .display
            .handle()
            .insert_client(server, Arc::new(ClientState::default()))
            .unwrap();
        (self.wire(client), handle)
    }
    fn recovery_client(&mut self) -> Wire {
        let (_, endpoint) = self.state.recovery_connection().unwrap();
        endpoint.set_nonblocking(true).unwrap();
        self.wire(endpoint)
    }
    fn wire(&mut self, client: UnixStream) -> Wire {
        let mut wire = Wire {
            socket: client,
            next: 2,
            bytes: vec![],
            events: vec![],
            closed: false,
            registry: None,
        };
        let registry = wire.id();
        wire.words(1, 1, &[registry]);
        wire.roundtrip(self);
        let mut globals = BTreeMap::new();
        for event in wire.take() {
            if event.object == registry && event.opcode == 0 {
                let name = word(&event.payload, 0);
                let len = word(&event.payload, 4) as usize;
                let end = 8 + len;
                let interface = std::str::from_utf8(&event.payload[8..end - 1])
                    .unwrap()
                    .to_owned();
                let version = word(&event.payload, (end + 3) & !3);
                globals.insert(interface, (name, version));
            }
        }
        for (interface, version) in [
            ("ext_session_lock_manager_v1", 1),
            ("wl_compositor", 4),
            ("wl_output", 1),
        ] {
            assert!(globals[interface].1 >= version);
        }
        wire.registry = Some((registry, globals));
        wire
    }
    fn step(&mut self) {
        self.display.dispatch_clients(&mut self.state).unwrap();
        self.display.flush_clients().unwrap();
    }
    fn confirm(&mut self) {
        let token = self
            .state
            .protected_frame()
            .expect("pending protected frame");
        self.state.protected_frame_presented(token);
    }
}

#[derive(Debug)]
struct Event {
    object: u32,
    opcode: u16,
    payload: Vec<u8>,
}
fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_ne_bytes(bytes[at..at + 4].try_into().unwrap())
}
fn push(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_ne_bytes());
}
struct Wire {
    socket: UnixStream,
    next: u32,
    bytes: Vec<u8>,
    events: Vec<Event>,
    closed: bool,
    registry: Option<Registry>,
}
impl Wire {
    fn id(&mut self) -> u32 {
        let id = self.next;
        self.next += 1;
        id
    }
    fn send(&mut self, object: u32, opcode: u16, payload: &[u8]) {
        assert_eq!(payload.len() % 4, 0);
        let mut message = Vec::new();
        push(&mut message, object);
        push(
            &mut message,
            (((payload.len() + 8) as u32) << 16) | u32::from(opcode),
        );
        message.extend_from_slice(payload);
        self.socket.write_all(&message).unwrap();
    }
    fn words(&mut self, object: u32, opcode: u16, words: &[u32]) {
        let mut payload = vec![];
        for &w in words {
            push(&mut payload, w);
        }
        self.send(object, opcode, &payload);
    }
    /// SCM_RIGHTS carries the pool fd; Wayland's wire body contains only
    /// the new object ID and the size, not an integer fd placeholder.
    fn shm_buffer(&mut self, width: u32, height: u32) -> u32 {
        use rustix::net::{sendmsg, SendAncillaryBuffer, SendAncillaryMessage, SendFlags};
        use std::{io::IoSlice, mem::MaybeUninit, os::fd::AsFd};
        let shm = self.bind("wl_shm", 1);
        let pool = self.id();
        let buffer = self.id();
        let stride = width.checked_mul(4).unwrap();
        let size = stride.checked_mul(height).unwrap();
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(&vec![0xff; size as usize]).unwrap();
        let mut message = Vec::new();
        for word in [shm, 16u32 << 16, pool, size] {
            push(&mut message, word);
        }
        let mut storage = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut ancillary = SendAncillaryBuffer::new(&mut storage);
        let fds = [file.as_fd()];
        assert!(ancillary.push(SendAncillaryMessage::ScmRights(&fds)));
        let n = sendmsg(
            &self.socket,
            &[IoSlice::new(&message)],
            &mut ancillary,
            SendFlags::empty(),
        )
        .unwrap();
        assert!(n > 0);
        self.socket.write_all(&message[n..]).unwrap();
        self.words(pool, 0, &[buffer, 0, width, height, stride, 0]); // ARGB8888
        self.words(pool, 1, &[]);
        buffer
    }
    fn attach_commit(&mut self, root: u32, buffer: u32) {
        self.words(root, 1, &[buffer, 0, 0]);
        self.words(root, 6, &[]);
    }
    fn bind(&mut self, interface: &str, version: u32) -> u32 {
        let id = self.id();
        let (registry, globals) = self.registry.as_ref().unwrap();
        let name = globals[interface].0;
        let registry = *registry;
        let mut payload = vec![];
        push(&mut payload, name);
        push(&mut payload, (interface.len() + 1) as u32);
        payload.extend_from_slice(interface.as_bytes());
        payload.push(0);
        while payload.len() % 4 != 0 {
            payload.push(0);
        }
        push(&mut payload, version);
        push(&mut payload, id);
        self.send(registry, 0, &payload);
        id
    }
    fn lock(&mut self, manager: u32) -> u32 {
        let id = self.id();
        self.words(manager, 1, &[id]);
        id
    }
    fn surface(&mut self, compositor: u32) -> u32 {
        let id = self.id();
        self.words(compositor, 0, &[id]);
        id
    }
    fn role(&mut self, lock: u32, root: u32, output: u32) -> u32 {
        let id = self.id();
        self.words(lock, 1, &[id, root, output]);
        id
    }
    fn read(&mut self) {
        let mut buf = [0u8; 8192];
        loop {
            match self.socket.read(&mut buf) {
                Ok(0) => {
                    self.closed = true;
                    break;
                }
                Ok(n) => self.bytes.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::ConnectionReset => {
                    self.closed = true;
                    break;
                }
                Err(e) => panic!("test wire read: {e}"),
            }
        }
        while self.bytes.len() >= 8 {
            let header = word(&self.bytes, 4);
            let size = (header >> 16) as usize;
            assert!(size >= 8 && size.is_multiple_of(4));
            if self.bytes.len() < size {
                break;
            }
            self.events.push(Event {
                object: word(&self.bytes, 0),
                opcode: header as u16,
                payload: self.bytes[8..size].to_vec(),
            });
            self.bytes.drain(..size);
        }
    }
    fn wait(&mut self, h: &mut Harness, condition: impl Fn(&[Event]) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            h.step();
            self.read();
            if condition(&self.events) {
                return;
            }
            assert!(!self.closed, "client disconnected: {:?}", self.events);
            assert!(
                Instant::now() < deadline,
                "timed out waiting for wire events: {:?}",
                self.events
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    fn roundtrip(&mut self, h: &mut Harness) {
        let callback = self.id();
        self.words(1, 0, &[callback]);
        self.wait(h, |events| {
            events.iter().any(|e| e.object == callback && e.opcode == 0)
        });
        assert!(
            !self.events.iter().any(|e| e.object == 1 && e.opcode == 0),
            "unexpected display error: {:?}",
            self.events
        );
    }
    fn error(&mut self, h: &mut Harness, object: u32, code: u32) {
        self.wait(h, |events| {
            events.iter().any(|e| e.object == 1 && e.opcode == 0)
        });
        let e = self
            .events
            .iter()
            .find(|e| e.object == 1 && e.opcode == 0)
            .unwrap();
        assert_eq!(word(&e.payload, 0), object);
        assert_eq!(word(&e.payload, 4), code);
    }
    fn take(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }
    fn saw(&self, object: u32, opcode: u16) -> bool {
        self.events
            .iter()
            .any(|e| e.object == object && e.opcode == opcode)
    }
    fn configure(&self, role: u32) -> u32 {
        let e = self
            .events
            .iter()
            .find(|e| e.object == role && e.opcode == 0)
            .expect("configure event");
        assert_eq!((word(&e.payload, 4), word(&e.payload, 8)), (64, 48));
        word(&e.payload, 0)
    }
}
fn setup(h: &mut Harness) -> (Wire, u32, u32, u32) {
    let mut w = h.client();
    let manager = w.bind("ext_session_lock_manager_v1", 1);
    let compositor = w.bind("wl_compositor", 4);
    let output = w.bind("wl_output", 1);
    w.roundtrip(h);
    w.take();
    (w, manager, compositor, output)
}

#[test]
fn lock_event_waits_for_presented_frame_and_owner_can_unlock() {
    let mut h = Harness::new();
    let (mut w, m, _, _) = setup(&mut h);
    let lock = w.lock(m);
    w.roundtrip(&mut h);
    assert!(!h.state.desktop_visible());
    assert!(!w.saw(lock, 0));
    h.confirm();
    w.roundtrip(&mut h);
    assert!(w.saw(lock, 0));
    w.words(lock, 2, &[]);
    w.roundtrip(&mut h);
    assert!(h.state.desktop_visible());
}
#[test]
fn rejected_same_client_object_cannot_unlock_confirmed_owner() {
    let mut h = Harness::new();
    let (mut w, m, _, _) = setup(&mut h);
    let owner = w.lock(m);
    w.roundtrip(&mut h);
    h.confirm();
    w.roundtrip(&mut h);
    assert!(w.saw(owner, 0));
    let rejected = w.lock(m);
    w.roundtrip(&mut h);
    assert!(w.saw(rejected, 1));
    w.words(rejected, 2, &[]);
    w.error(&mut h, rejected, 1);
    assert!(!h.state.desktop_visible());
}
#[test]
fn foreign_client_rejection_does_not_destroy_owner() {
    let mut h = Harness::new();
    let (mut a, m, _, _) = setup(&mut h);
    let owner = a.lock(m);
    a.roundtrip(&mut h);
    h.confirm();
    a.roundtrip(&mut h);
    let (mut b, n, c, o) = setup(&mut h);
    let rejected = b.lock(n);
    b.roundtrip(&mut h);
    assert!(b.saw(rejected, 1));
    let root = b.surface(c);
    let role = b.role(rejected, root, o);
    b.error(&mut h, rejected, 1);
    assert!(!b.saw(role, 0));
    assert!(!h.state.desktop_visible());
    a.words(owner, 2, &[]);
    a.roundtrip(&mut h);
    assert!(h.state.desktop_visible());
}
#[test]
fn exact_surface_destroy_and_replacement_stays_protected() {
    let mut h = Harness::new();
    let (mut w, m, c, o) = setup(&mut h);
    let lock = w.lock(m);
    let root = w.surface(c);
    let role = w.role(lock, root, o);
    w.roundtrip(&mut h);
    let serial = w.configure(role);
    w.words(role, 1, &[serial]);
    w.roundtrip(&mut h);
    assert!(h.state.lock_surface().is_none());
    w.words(role, 0, &[]);
    w.roundtrip(&mut h);
    let second = w.surface(c);
    let new_role = w.role(lock, second, o);
    w.roundtrip(&mut h);
    assert_ne!(w.configure(new_role), serial);
    // Destruction of the previous root must not clear the replacement.
    w.words(root, 0, &[]);
    w.roundtrip(&mut h);
    assert_eq!(
        h.state
            .lock_protocol
            .surface
            .as_ref()
            .unwrap()
            .role
            .id()
            .protocol_id(),
        new_role
    );
    h.confirm();
    w.roundtrip(&mut h);
    assert!(w.saw(lock, 0));
    assert!(!h.state.desktop_visible());
    w.words(lock, 2, &[]);
    w.roundtrip(&mut h);
    assert!(h.state.desktop_visible());
}
#[test]
fn invalid_ack_and_commit_remain_protected() {
    for ack in [false, true] {
        let mut h = Harness::new();
        let (mut w, m, c, o) = setup(&mut h);
        let lock = w.lock(m);
        let root = w.surface(c);
        let role = w.role(lock, root, o);
        w.roundtrip(&mut h);
        let serial = w.configure(role);
        if ack {
            w.words(role, 1, &[serial.wrapping_add(1)]);
            w.error(&mut h, role, 3);
        } else {
            w.words(root, 6, &[]);
            w.error(&mut h, role, 0);
        }
        assert!(!h.state.desktop_visible());
        assert!(h.state.lock_surface().is_none());
    }
}
#[test]
fn premature_unlock_and_owner_disconnect_fail_closed() {
    let mut h = Harness::new();
    let (mut w, m, _, _) = setup(&mut h);
    let lock = w.lock(m);
    w.roundtrip(&mut h);
    w.words(lock, 2, &[]);
    w.error(&mut h, lock, 1);
    assert!(!h.state.desktop_visible());
    for confirmed in [false, true] {
        let mut h = Harness::new();
        let (mut w, m, _, _) = setup(&mut h);
        let _lock = w.lock(m);
        w.roundtrip(&mut h);
        if confirmed {
            h.confirm();
            w.roundtrip(&mut h);
        }
        drop(w);
        let deadline = Instant::now() + Duration::from_secs(3);
        while h.state.lock_protocol.owner.is_some() {
            h.step();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!h.state.desktop_visible());
        assert!(h.state.protected_frame().is_none());
        let (mut other, m, _, _) = setup(&mut h);
        let rejected = other.lock(m);
        other.roundtrip(&mut h);
        assert!(other.saw(rejected, 1));
        assert!(!h.state.desktop_visible());
    }
}

#[test]
fn actual_shm_buffer_maps_lock_root_and_excludes_other_focus() {
    let mut h = Harness::new();
    let (mut w, m, c, o) = setup(&mut h);
    let lock = w.lock(m);
    let root = w.surface(c);
    let role = w.role(lock, root, o);
    w.roundtrip(&mut h);
    let serial = w.configure(role);
    w.words(role, 1, &[serial]);
    let buffer = w.shm_buffer(64, 48);
    w.attach_commit(root, buffer);
    w.roundtrip(&mut h);
    let accepted = h
        .state
        .lock_surface()
        .expect("valid shared memory root")
        .clone();
    assert_eq!(accepted.id().protocol_id(), root);
    h.state.sync_input_boundary(0);
    assert_eq!(
        h.state.seat.get_keyboard().unwrap().current_focus(),
        Some(accepted.clone())
    );
    assert_eq!(
        h.state.input_pointer_focus().map(|(s, _)| s),
        Some(accepted)
    );
    assert!(!h.state.desktop_visible());
    assert!(!w.saw(lock, 0));
    h.confirm();
    w.roundtrip(&mut h);
    assert!(w.saw(lock, 0));
    w.words(role, 0, &[]);
    w.roundtrip(&mut h);
    h.state.sync_input_boundary(0);
    assert!(h.state.lock_surface().is_none());
    assert!(h
        .state
        .seat
        .get_keyboard()
        .unwrap()
        .current_focus()
        .is_none());
    assert!(h
        .state
        .seat
        .get_pointer()
        .unwrap()
        .current_focus()
        .is_none());
    assert!(!h.state.desktop_visible());
    let next = w.surface(c);
    let role2 = w.role(lock, next, o);
    w.roundtrip(&mut h);
    w.words(role2, 1, &[w.configure(role2)]);
    w.attach_commit(next, buffer);
    w.roundtrip(&mut h);
    assert_eq!(h.state.lock_surface().unwrap().id().protocol_id(), next);
    w.words(lock, 2, &[]);
    w.roundtrip(&mut h);
    assert!(h.state.desktop_visible());
}
#[test]
fn wrong_dimensions_and_null_buffers_fail_closed() {
    for wrong_dimensions in [true, false] {
        let mut h = Harness::new();
        let (mut w, m, c, o) = setup(&mut h);
        let lock = w.lock(m);
        let root = w.surface(c);
        let role = w.role(lock, root, o);
        w.roundtrip(&mut h);
        w.words(role, 1, &[w.configure(role)]);
        if wrong_dimensions {
            let buffer = w.shm_buffer(63, 48);
            w.attach_commit(root, buffer);
            w.error(&mut h, role, 2);
        } else {
            let buffer = w.shm_buffer(64, 48);
            w.attach_commit(root, buffer);
            w.roundtrip(&mut h);
            assert!(h.state.lock_surface().is_some());
            h.confirm();
            w.roundtrip(&mut h);
            w.attach_commit(root, 0);
            w.error(&mut h, role, 1);
        }
        h.state.sync_input_boundary(0);
        assert!(!h.state.desktop_visible());
        assert!(h.state.lock_surface().is_none());
        assert!(h
            .state
            .seat
            .get_keyboard()
            .unwrap()
            .current_focus()
            .is_none());
    }
}
#[test]
fn preexisting_buffer_cannot_become_lock_role() {
    let mut h = Harness::new();
    let (mut w, m, c, o) = setup(&mut h);
    let root = w.surface(c);
    let buffer = w.shm_buffer(64, 48);
    w.attach_commit(root, buffer);
    w.roundtrip(&mut h);
    let lock = w.lock(m);
    let _role = w.role(lock, root, o);
    w.error(&mut h, lock, 4);
    assert!(!h.state.desktop_visible());
    assert!(h.state.lock_surface().is_none());
}

#[test]
fn private_recovery_rejects_public_clients_and_stale_presentation() {
    let mut h = Harness::new();
    let (mut old, m, _, _) = setup(&mut h);
    let old_lock = old.lock(m);
    old.roundtrip(&mut h);
    let stale = h.state.protected_frame().unwrap();
    h.state.prepare_protected_recovery();
    assert!(!h.state.desktop_visible());
    assert!(h.state.protected_frame().is_none());
    assert!(h.state.lock_protocol.owner.is_none());
    let (mut foreign, n, _, _) = setup(&mut h);
    let rejected = foreign.lock(n);
    foreign.roundtrip(&mut h);
    assert!(foreign.saw(rejected, 1));
    let mut recovery = h.recovery_client();
    assert!(h.state.recovery_connection().is_err());
    let mgr = recovery.bind("ext_session_lock_manager_v1", 1);
    let compositor = recovery.bind("wl_compositor", 4);
    let output = recovery.bind("wl_output", 1);
    let lock = recovery.lock(mgr);
    let root = recovery.surface(compositor);
    let role = recovery.role(lock, root, output);
    recovery.roundtrip(&mut h);
    assert!(!recovery.saw(lock, 1));
    assert!(!recovery.saw(lock, 0));
    let serial = recovery.configure(role);
    recovery.words(role, 1, &[serial]);
    let buffer = recovery.shm_buffer(64, 48);
    recovery.attach_commit(root, buffer);
    recovery.roundtrip(&mut h);
    assert!(h.state.lock_surface().is_some());
    h.state.sync_input_boundary(0);
    assert!(h
        .state
        .seat
        .get_keyboard()
        .unwrap()
        .current_focus()
        .is_none());
    assert!(h.state.input_pointer_focus().is_none());
    h.state.protected_frame_presented(stale);
    recovery.roundtrip(&mut h);
    assert!(!recovery.saw(lock, 0));
    old.words(old_lock, 2, &[]);
    old.error(&mut h, old_lock, 1);
    assert!(!h.state.desktop_visible());
    h.confirm();
    recovery.roundtrip(&mut h);
    assert!(recovery.saw(lock, 0));
    h.state.sync_input_boundary(0);
    assert!(h
        .state
        .seat
        .get_keyboard()
        .unwrap()
        .current_focus()
        .is_some());
    assert!(h.state.input_pointer_focus().is_some());
    recovery.words(lock, 2, &[]);
    recovery.roundtrip(&mut h);
    assert!(h.state.desktop_visible());
}

#[test]
fn cancelled_recovery_grant_cannot_claim_a_later_generation() {
    let mut h = Harness::new();
    let (mut old, m, _, _) = setup(&mut h);
    let _old = old.lock(m);
    old.roundtrip(&mut h);
    h.state.prepare_protected_recovery();
    let (first, endpoint) = h.state.recovery_connection().unwrap();
    endpoint.set_nonblocking(true).unwrap();
    let mut abandoned = h.wire(endpoint);
    assert!(h.state.recovery_pending(&first));
    h.state.revoke_recovery(&first);
    assert!(!h.state.recovery_pending(&first));
    let (second, endpoint) = h.state.recovery_connection().unwrap();
    endpoint.set_nonblocking(true).unwrap();
    let mut replacement = h.wire(endpoint);
    h.state.revoke_recovery(&first); // stale cleanup must not cancel second grant
    let m = abandoned.bind("ext_session_lock_manager_v1", 1);
    let rejected = abandoned.lock(m);
    abandoned.roundtrip(&mut h);
    assert!(abandoned.saw(rejected, 1));
    let m = replacement.bind("ext_session_lock_manager_v1", 1);
    let owner = replacement.lock(m);
    replacement.roundtrip(&mut h);
    assert!(!h.state.recovery_confirmed(&second));
    assert!(h.state.recovery_pending(&second));
    assert!(!h.state.recovery_pending(&first));
    h.confirm();
    replacement.roundtrip(&mut h);
    assert!(h.state.recovery_confirmed(&second));
    assert!(!h.state.recovery_pending(&second));
    h.state.revoke_recovery(&first);
    assert!(h.state.recovery_confirmed(&second));
    h.state.revoke_recovery(&second);
    assert!(!h.state.recovery_pending(&second));
    assert!(!h.state.recovery_confirmed(&second));
    assert!(!h.state.desktop_visible());
    assert!(h.state.session_lock.orphaned());
    replacement.words(owner, 2, &[]);
    replacement.error(&mut h, owner, 1);
    assert!(!h.state.desktop_visible());
}

#[test]
fn recovery_authority_ends_after_unlock_or_owner_loss() {
    for unlock in [true, false] {
        let mut h = Harness::new();
        let (mut old, m, _, _) = setup(&mut h);
        old.lock(m);
        old.roundtrip(&mut h);
        h.state.prepare_protected_recovery();
        let (id, endpoint) = h.state.recovery_connection().unwrap();
        endpoint.set_nonblocking(true).unwrap();
        let mut w = h.wire(endpoint);
        let m = w.bind("ext_session_lock_manager_v1", 1);
        let owner = w.lock(m);
        w.roundtrip(&mut h);
        assert!(h.state.recovery_pending(&id));
        h.confirm();
        w.roundtrip(&mut h);
        assert!(h.state.recovery_confirmed(&id));
        if unlock {
            w.words(owner, 2, &[]);
            w.roundtrip(&mut h);
        } else {
            drop(w);
            let until = Instant::now() + Duration::from_secs(2);
            while h.state.recovery_confirmed(&id) && Instant::now() < until {
                h.step();
            }
            h.step();
        }
        assert!(!h.state.recovery_pending(&id));
        assert!(!h.state.recovery_confirmed(&id));
        assert_eq!(h.state.desktop_visible(), unlock);
    }
}

#[test]
fn actual_recovery_client_binds_keyboard_without_unlocking() {
    use std::net::Shutdown;
    // Close the endpoint even if the test panics while the client blocks.
    struct Stop(UnixStream);
    impl Drop for Stop {
        fn drop(&mut self) {
            let _ = self.0.shutdown(Shutdown::Both);
        }
    }
    let mut h = Harness::new();
    let (mut old, m, _, _) = setup(&mut h);
    let _old = old.lock(m);
    old.roundtrip(&mut h);
    h.state.prepare_protected_recovery();
    let (id, endpoint) = h.state.recovery_connection().unwrap();
    let stop = Stop(endpoint.try_clone().unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let _ = tx.send(atelier_recovery_locker::hold_black(endpoint));
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    while h.state.lock_surface().is_none() {
        h.step();
        if worker.is_finished() {
            panic!("recovery client exited before mapping: {:?}", rx.try_recv());
        }
        assert!(Instant::now() < deadline, "recovery client did not map");
        std::thread::sleep(Duration::from_millis(1));
    }
    h.confirm();
    h.state.sync_input_boundary(0);
    assert!(h.state.recovery_confirmed(&id));
    assert!(!h.state.desktop_visible());
    let keyboard = h.state.seat.get_keyboard().unwrap();
    assert!(keyboard.current_focus().is_some());
    // XKB keycodes for A and Return: the black-only client must not
    // collect text or turn them into authentication or unlock requests.
    for key in [38u32, 36] {
        for event in [KeyState::Pressed, KeyState::Released] {
            keyboard.input(
                &mut h.state,
                key.into(),
                event,
                SERIAL_COUNTER.next_serial(),
                0,
                |_, _, _| FilterResult::<()>::Forward,
            );
        }
    }
    let until = Instant::now() + Duration::from_millis(200);
    while Instant::now() < until {
        h.step();
        if worker.is_finished() {
            panic!(
                "recovery client exited on keyboard events: {:?}",
                rx.try_recv()
            );
        }
        assert!(h.state.recovery_confirmed(&id));
        assert!(!h.state.desktop_visible());
        std::thread::sleep(Duration::from_millis(1));
    }
    drop(stop);
    assert!(rx.recv_timeout(Duration::from_secs(3)).unwrap().is_err());
    worker.join().unwrap();
    h.step();
    assert!(!h.state.desktop_visible());
}

// Core data-device tests use the existing private native-session harness.
// Focus is driven directly through the actual seat, not physical input.
fn clipboard_string(value: &str) -> Vec<u8> {
    let mut bytes = vec![];
    push(&mut bytes, (value.len() + 1) as u32);
    bytes.extend_from_slice(value.as_bytes());
    bytes.push(0);
    while bytes.len() % 4 != 0 {
        bytes.push(0);
    }
    bytes
}

struct SelectionClient {
    wire: Wire,
    manager: u32,
    device: u32,
    root: u32,
    surface: smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
}
impl SelectionClient {
    fn new(h: &mut Harness) -> Self {
        let (mut wire, client) = h.client_with_handle();
        let manager = wire.bind("wl_data_device_manager", 3);
        let seat = wire.bind("wl_seat", 5);
        let compositor = wire.bind("wl_compositor", 4);
        let root = wire.surface(compositor);
        let device = wire.id();
        wire.words(manager, 1, &[device, seat]);
        wire.roundtrip(h);
        wire.take();
        let surface = client
            .object_from_protocol_id(&h.display.handle(), root)
            .unwrap();
        Self {
            wire,
            manager,
            device,
            root,
            surface,
        }
    }
    fn focus(&mut self, h: &mut Harness) {
        let keyboard = h.state.seat.get_keyboard().unwrap();
        keyboard.set_focus(
            &mut h.state,
            Some(self.surface.clone()),
            SERIAL_COUNTER.next_serial(),
        );
        self.wire.roundtrip(h);
    }
    fn source(&mut self, mime: &str) -> u32 {
        let source = self.wire.id();
        self.wire.words(self.manager, 0, &[source]);
        self.wire.send(source, 0, &clipboard_string(mime));
        source
    }
    fn select(&mut self, h: &mut Harness, source: u32) {
        let serial: u32 = SERIAL_COUNTER.next_serial().into();
        self.wire.words(self.device, 1, &[source, serial]);
        self.wire.roundtrip(h);
    }
    fn selection(&self) -> Option<u32> {
        self.wire
            .events
            .iter()
            .rev()
            .find(|e| e.object == self.device && e.opcode == 5)
            .map(|e| word(&e.payload, 0))
    }
    fn offered(&self, offer: u32, mime: &str) -> bool {
        self.wire
            .events
            .iter()
            .any(|e| e.object == offer && e.opcode == 0 && e.payload == clipboard_string(mime))
    }
}

#[test]
fn clipboard_focus_mime_replacement_and_clear() {
    let mut h = Harness::new();
    let mut a = SelectionClient::new(&mut h);
    let mut b = SelectionClient::new(&mut h);
    a.focus(&mut h);
    a.wire.take();
    b.wire.take();
    let first = a.source("text/plain");
    a.select(&mut h, first);
    b.wire.roundtrip(&mut h);
    assert!(
        b.selection().is_none(),
        "unfocused client received selection"
    );
    // A nonfocused client may create a source but must not change selection.
    let foreign = b.source("application/x-foreign");
    b.select(&mut h, foreign);
    b.focus(&mut h);
    let offer = b
        .selection()
        .filter(|id| *id != 0)
        .expect("focused selection offer");
    assert!(b.offered(offer, "text/plain"));
    assert!(!b.offered(offer, "application/x-foreign"));
    b.wire.take();
    let second = b.source("text/html");
    b.select(&mut h, second);
    let offer = b
        .selection()
        .filter(|id| *id != 0)
        .expect("replacement selection");
    assert!(b.offered(offer, "text/html"));
    a.wire.roundtrip(&mut h);
    assert!(a.wire.saw(first, 2), "previous source not cancelled");
    b.wire.take();
    b.select(&mut h, 0);
    assert_eq!(b.selection(), Some(0));
    a.wire.take();
    a.focus(&mut h);
    assert_eq!(a.selection(), Some(0));
}

fn transfer_selection_payload(
    h: &mut Harness,
    a: &mut SelectionClient,
    b: &mut SelectionClient,
    source: u32,
    offer: u32,
    mime: &str,
    bytes: &[u8],
) {
    use rustix::net::{
        recvmsg, sendmsg, RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags,
        SendAncillaryBuffer, SendAncillaryMessage, SendFlags,
    };
    use std::{
        io::{IoSlice, IoSliceMut, Seek, SeekFrom},
        mem::MaybeUninit,
        os::fd::AsFd,
    };
    let mut sink = tempfile::tempfile().unwrap();
    let payload = clipboard_string(mime);
    let mut message = vec![];
    push(&mut message, offer);
    push(&mut message, (((payload.len() + 8) as u32) << 16) | 1);
    message.extend_from_slice(&payload);
    let mut storage = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut ancillary = SendAncillaryBuffer::new(&mut storage);
    let fds = [sink.as_fd()];
    assert!(ancillary.push(SendAncillaryMessage::ScmRights(&fds)));
    let sent = sendmsg(
        &b.wire.socket,
        &[IoSlice::new(&message)],
        &mut ancillary,
        SendFlags::empty(),
    )
    .unwrap();
    assert!(sent > 0);
    b.wire.socket.write_all(&message[sent..]).unwrap();
    // Do not use Wire::read here: the source's send event carries an fd.
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut received = vec![];
    let mut handles = vec![];
    loop {
        h.step();
        let mut data = [0u8; 4096];
        let mut control = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(4))];
        let mut ancillary = RecvAncillaryBuffer::new(&mut control);
        match recvmsg(
            &a.wire.socket,
            &mut [IoSliceMut::new(&mut data)],
            &mut ancillary,
            RecvFlags::CMSG_CLOEXEC,
        ) {
            Ok(msg) => {
                assert!(msg.bytes > 0);
                received.extend_from_slice(&data[..msg.bytes]);
                for item in ancillary.drain() {
                    if let RecvAncillaryMessage::ScmRights(fds) = item {
                        handles.extend(fds);
                    }
                }
            }
            Err(error) if error == rustix::io::Errno::AGAIN => {}
            Err(error) => panic!("receive clipboard descriptor: {error}"),
        }
        if received.len() >= 8 {
            let size = (word(&received, 4) >> 16) as usize;
            if received.len() >= size && !handles.is_empty() {
                assert_eq!(word(&received, 0), source);
                assert_eq!(word(&received, 4) as u16, 1);
                assert_eq!(&received[8..size], payload.as_slice());
                assert_eq!(handles.len(), 1);
                break;
            }
        }
        assert!(Instant::now() < deadline, "clipboard send event/fd missing");
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut writer = std::fs::File::from(handles.pop().unwrap());
    writer.write_all(bytes).unwrap();
    drop(writer);
    sink.seek(SeekFrom::Start(0)).unwrap();
    let mut copied = vec![];
    sink.read_to_end(&mut copied).unwrap();
    assert_eq!(copied, bytes);
}

#[test]
fn clipboard_transfers_actual_payload_between_clients() {
    let mut h = Harness::new();
    let mut a = SelectionClient::new(&mut h);
    let mut b = SelectionClient::new(&mut h);
    a.focus(&mut h);
    let source = a.source("text/plain");
    a.select(&mut h, source);
    b.focus(&mut h);
    let offer = b.selection().filter(|id| *id != 0).unwrap();
    assert!(b.offered(offer, "text/plain"));
    a.wire.roundtrip(&mut h);
    a.wire.take();
    transfer_selection_payload(
        &mut h,
        &mut a,
        &mut b,
        source,
        offer,
        "text/plain",
        b"Atelier clipboard roundtrip",
    );
}

#[test]
fn drag_origin_must_match_active_implicit_grab() {
    use smithay::{
        backend::input::ButtonState,
        input::pointer::{ButtonEvent, MotionEvent},
    };
    let mut h = Harness::new();
    let mut a = SelectionClient::new(&mut h);
    let mut b = SelectionClient::new(&mut h);
    let pointer = h.state.seat.get_pointer().unwrap();
    let serial = SERIAL_COUNTER.next_serial();
    pointer.motion(
        &mut h.state,
        Some((a.surface.clone(), (0.0, 0.0).into())),
        &MotionEvent {
            location: (5.0, 5.0).into(),
            serial,
            time: 1,
        },
    );
    pointer.button(
        &mut h.state,
        &ButtonEvent {
            button: 272,
            state: ButtonState::Pressed,
            serial,
            time: 2,
        },
    );
    assert!(pointer.has_grab(serial));
    let raw: u32 = serial.into();
    let bad = b.source("text/plain");
    b.wire.words(b.device, 0, &[bad, b.root, 0, raw]);
    b.wire.roundtrip(&mut h);
    assert!(
        pointer.current_focus().is_some(),
        "foreign request replaced grab"
    );
    let good = a.source("text/plain");
    a.wire
        .words(a.device, 0, &[good, a.root, 0, raw.wrapping_add(1)]);
    a.wire.roundtrip(&mut h);
    assert!(
        pointer.current_focus().is_some(),
        "wrong serial replaced grab"
    );
    // A fresh valid source and correct origin should still start a drag.
    let good = a.source("text/plain");
    a.wire.words(a.device, 0, &[good, a.root, 0, raw]);
    a.wire.roundtrip(&mut h);
    assert!(
        pointer.current_focus().is_none(),
        "valid drag did not clear ordinary focus"
    );
    pointer.button(
        &mut h.state,
        &ButtonEvent {
            button: 272,
            state: ButtonState::Released,
            serial: SERIAL_COUNTER.next_serial(),
            time: 3,
        },
    );
    assert!(!pointer.is_grabbed());
}

fn start_test_drag(h: &mut Harness, a: &mut SelectionClient) -> u32 {
    use smithay::{
        backend::input::ButtonState,
        input::pointer::{ButtonEvent, MotionEvent},
    };
    let pointer = h.state.seat.get_pointer().unwrap();
    let serial = SERIAL_COUNTER.next_serial();
    pointer.motion(
        &mut h.state,
        Some((a.surface.clone(), (0.0, 0.0).into())),
        &MotionEvent {
            location: (5.0, 5.0).into(),
            serial,
            time: 1,
        },
    );
    pointer.button(
        &mut h.state,
        &ButtonEvent {
            button: 272,
            state: ButtonState::Pressed,
            serial,
            time: 2,
        },
    );
    assert!(pointer.has_grab(serial));
    let source = a.source("text/plain");
    a.wire.words(source, 2, &[1]); // wl_data_source.set_actions: copy
    let raw: u32 = serial.into();
    a.wire.words(a.device, 0, &[source, a.root, 0, raw]);
    a.wire.roundtrip(h);
    assert!(pointer.current_focus().is_none());
    // Even the correct original serial and origin must not replace a live drag.
    let duplicate = a.source("text/plain");
    a.wire.words(duplicate, 2, &[1]);
    a.wire.words(a.device, 0, &[duplicate, a.root, 0, raw]);
    a.wire.roundtrip(h);
    assert!(pointer.current_focus().is_none());
    source
}

fn enter_test_drag(h: &mut Harness, b: &mut SelectionClient) -> (u32, u32) {
    use smithay::input::pointer::MotionEvent;
    let pointer = h.state.seat.get_pointer().unwrap();
    b.wire.take();
    pointer.motion(
        &mut h.state,
        Some((b.surface.clone(), (20.0, 0.0).into())),
        &MotionEvent {
            location: (25.0, 5.0).into(),
            serial: SERIAL_COUNTER.next_serial(),
            time: 3,
        },
    );
    b.wire.roundtrip(h);
    let enter = b
        .wire
        .events
        .iter()
        .find(|e| e.object == b.device && e.opcode == 1)
        .expect("drag enter");
    let serial = word(&enter.payload, 0);
    assert_eq!(word(&enter.payload, 4), b.root);
    let offer = word(&enter.payload, 16);
    assert_ne!(offer, 0);
    assert!(b.offered(offer, "text/plain"));
    assert!(b
        .wire
        .events
        .iter()
        .any(|e| e.object == offer && e.opcode == 1 && word(&e.payload, 0) == 1));
    (offer, serial)
}

fn accept_test_drag(h: &mut Harness, b: &mut SelectionClient, offer: u32, serial: u32, mime: &str) {
    let mut payload = vec![];
    push(&mut payload, serial);
    payload.extend_from_slice(&clipboard_string(mime));
    b.wire.send(offer, 0, &payload);
    b.wire.words(offer, 4, &[1, 1]); // wl_data_offer.set_actions: copy, preferred copy
    b.wire.roundtrip(h);
    assert!(b
        .wire
        .events
        .iter()
        .any(|e| e.object == offer && e.opcode == 2 && word(&e.payload, 0) == 1));
}

fn release_test_drag(h: &mut Harness) {
    use smithay::{backend::input::ButtonState, input::pointer::ButtonEvent};
    let pointer = h.state.seat.get_pointer().unwrap();
    pointer.button(
        &mut h.state,
        &ButtonEvent {
            button: 272,
            state: ButtonState::Released,
            serial: SERIAL_COUNTER.next_serial(),
            time: 4,
        },
    );
    assert!(!pointer.is_grabbed());
}

#[test]
fn drag_copy_negotiates_transfers_and_finishes() {
    let mut h = Harness::new();
    let mut a = SelectionClient::new(&mut h);
    let mut b = SelectionClient::new(&mut h);
    let source = start_test_drag(&mut h, &mut a);
    let (offer, serial) = enter_test_drag(&mut h, &mut b);
    accept_test_drag(&mut h, &mut b, offer, serial, "text/plain");
    b.wire.take();
    release_test_drag(&mut h);
    b.wire.roundtrip(&mut h);
    assert!(b.wire.saw(b.device, 4), "target missing drop");
    a.wire.roundtrip(&mut h);
    assert!(a.wire.saw(source, 3), "source missing dnd_drop_performed");
    assert!(a
        .wire
        .events
        .iter()
        .any(|e| e.object == source && e.opcode == 5 && word(&e.payload, 0) == 1));
    a.wire.take();
    transfer_selection_payload(
        &mut h,
        &mut a,
        &mut b,
        source,
        offer,
        "text/plain",
        b"Atelier drag payload",
    );
    b.wire.words(offer, 3, &[]);
    b.wire.roundtrip(&mut h); // finish
    a.wire.roundtrip(&mut h);
    assert!(a.wire.saw(source, 4), "source missing dnd_finished");
    assert!(!a.wire.saw(source, 2), "completed drag was cancelled");
}

#[test]
fn drag_rejected_mime_or_left_target_cancels_without_drop() {
    use smithay::input::pointer::MotionEvent;
    for leave in [false, true] {
        let mut h = Harness::new();
        let mut a = SelectionClient::new(&mut h);
        let mut b = SelectionClient::new(&mut h);
        let source = start_test_drag(&mut h, &mut a);
        let (offer, serial) = enter_test_drag(&mut h, &mut b);
        accept_test_drag(
            &mut h,
            &mut b,
            offer,
            serial,
            if leave {
                "text/plain"
            } else {
                "application/x-unsupported"
            },
        );
        b.wire.take();
        if leave {
            let pointer = h.state.seat.get_pointer().unwrap();
            pointer.motion(
                &mut h.state,
                None,
                &MotionEvent {
                    location: (60.0, 40.0).into(),
                    serial: SERIAL_COUNTER.next_serial(),
                    time: 4,
                },
            );
            b.wire.roundtrip(&mut h);
            assert!(b.wire.saw(b.device, 2), "missing drag leave");
        }
        release_test_drag(&mut h);
        b.wire.roundtrip(&mut h);
        assert!(!b.wire.saw(b.device, 4), "cancelled drag delivered a drop");
        a.wire.roundtrip(&mut h);
        assert!(a.wire.saw(source, 2), "source not cancelled");
        assert!(!a.wire.saw(source, 3));
    }
}

#[test]
fn clipboard_owner_disconnect_clears_focused_receiver() {
    let mut h = Harness::new();
    let mut a = SelectionClient::new(&mut h);
    let mut b = SelectionClient::new(&mut h);
    a.focus(&mut h);
    let source = a.source("text/plain");
    a.select(&mut h, source);
    b.focus(&mut h);
    assert!(b.selection().is_some_and(|id| id != 0));
    b.wire.take();
    drop(a);
    let device = b.device;
    b.wire.wait(&mut h, |events| {
        events
            .iter()
            .any(|e| e.object == device && e.opcode == 5 && word(&e.payload, 0) == 0)
    });
    assert_eq!(b.selection(), Some(0));
}

// Sends wl_data_offer.receive and reports whether the source was asked for data.
fn stale_offer_reaches_source(
    h: &mut Harness,
    a: &mut SelectionClient,
    b: &mut SelectionClient,
    source: u32,
    offer: u32,
) -> bool {
    use rustix::net::{sendmsg, SendAncillaryBuffer, SendAncillaryMessage, SendFlags};
    use std::{io::IoSlice, mem::MaybeUninit, os::fd::AsFd};
    let sink = tempfile::tempfile().unwrap();
    let payload = clipboard_string("text/plain");
    let mut message = vec![];
    push(&mut message, offer);
    push(&mut message, (((payload.len() + 8) as u32) << 16) | 1);
    message.extend_from_slice(&payload);
    let mut storage = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut ancillary = SendAncillaryBuffer::new(&mut storage);
    let fds = [sink.as_fd()];
    assert!(ancillary.push(SendAncillaryMessage::ScmRights(&fds)));
    let sent = sendmsg(
        &b.wire.socket,
        &[IoSlice::new(&message)],
        &mut ancillary,
        SendFlags::empty(),
    )
    .unwrap();
    assert_eq!(sent, message.len());
    b.wire.roundtrip(h);
    a.wire.roundtrip(h);
    // wl_data_source.send is opcode 1.
    a.wire.saw(source, 1)
}

#[test]
fn clipboard_is_cleared_and_frozen_across_lock() {
    let mut h = Harness::new();
    let mut a = SelectionClient::new(&mut h);
    let mut b = SelectionClient::new(&mut h);
    a.focus(&mut h);
    let source = a.source("text/plain");
    a.select(&mut h, source);

    let (mut locker, manager, _, _) = setup(&mut h);
    let lock = locker.lock(manager);
    locker.roundtrip(&mut h);
    a.wire.roundtrip(&mut h);
    assert!(
        a.wire.saw(source, 2),
        "selection source not cancelled on lock"
    );
    let during = a.source("text/plain");
    a.select(&mut h, during);

    h.confirm();
    locker.roundtrip(&mut h);
    locker.words(lock, 2, &[]);
    locker.roundtrip(&mut h);
    assert!(h.state.desktop_visible());
    b.wire.take();
    b.focus(&mut h);
    assert!(
        b.selection().is_none_or(|id| id == 0),
        "clipboard survived or was set during lock"
    );
}

// Known gap: Smithay 0.7 offers stay usable after their selection is revoked.
// Run with `-- --ignored`; remove the attribute once offers are revoked.
#[test]
#[ignore = "stale offers are not revoked yet, see docs/SELECTION_TESTS.md"]
fn clipboard_offer_is_revoked_by_lock() {
    let mut h = Harness::new();
    let mut a = SelectionClient::new(&mut h);
    let mut b = SelectionClient::new(&mut h);
    a.focus(&mut h);
    let source = a.source("text/plain");
    a.select(&mut h, source);
    b.focus(&mut h);
    let offer = b.selection().filter(|id| *id != 0).unwrap();

    let (mut locker, manager, _, _) = setup(&mut h);
    locker.lock(manager);
    locker.roundtrip(&mut h);
    a.wire.roundtrip(&mut h);
    a.wire.take();
    assert!(!stale_offer_reaches_source(
        &mut h, &mut a, &mut b, source, offer
    ));
}

#[test]
fn clipboard_rejects_older_selection_serial() {
    let mut h = Harness::new();
    let mut a = SelectionClient::new(&mut h);
    a.focus(&mut h);
    let older: u32 = SERIAL_COUNTER.next_serial().into();
    let current = a.source("text/plain");
    a.select(&mut h, current);
    a.wire.take();
    let stale = a.source("text/html");
    a.wire.words(a.device, 1, &[stale, older]);
    a.wire.roundtrip(&mut h);
    assert!(
        !a.wire.saw(current, 2),
        "older serial replaced the selection"
    );
}

#[test]
fn clipboard_rejects_unissued_serial_without_blocking_later_requests() {
    let mut h = Harness::new();
    let mut a = SelectionClient::new(&mut h);
    a.focus(&mut h);
    let current = a.source("text/plain");
    a.select(&mut h, current);
    a.wire.take();
    let future = u32::from(SERIAL_COUNTER.next_serial()).wrapping_add(1_000_000);
    let forged = a.source("text/html");
    a.wire.words(a.device, 1, &[forged, future]);
    a.wire.roundtrip(&mut h);
    assert!(
        !a.wire.saw(current, 2),
        "unissued serial replaced the selection"
    );
    let next = a.source("text/uri-list");
    a.select(&mut h, next);
    assert!(a.wire.saw(current, 2), "later valid request was blocked");
}

#[test]
fn destroying_replaced_source_does_not_clear_current_clipboard() {
    let mut h = Harness::new();
    let mut a = SelectionClient::new(&mut h);
    let mut b = SelectionClient::new(&mut h);
    a.focus(&mut h);
    let first = a.source("text/plain");
    a.select(&mut h, first);
    b.focus(&mut h);
    let second = b.source("text/html");
    b.select(&mut h, second);
    b.wire.take();
    a.wire.words(first, 1, &[]);
    a.wire.roundtrip(&mut h);
    b.wire.roundtrip(&mut h);
    assert_ne!(b.selection(), Some(0));
    a.wire.take();
    a.focus(&mut h);
    let offer = a
        .selection()
        .filter(|id| *id != 0)
        .expect("replacement survives old source destruction");
    assert!(a.offered(offer, "text/html"));
    b.wire.words(second, 1, &[]);
    b.wire.roundtrip(&mut h);
    a.wire.roundtrip(&mut h);
    assert_eq!(a.selection(), Some(0));
}

#[test]
fn grid_respects_committed_xdg_size_hints_and_recovers_from_impossible_minimum() {
    let mut h = Harness::new();
    h.state.layout = atelier_config::Layout::Grid;
    h.state.resize(800, 600);
    let mut w = h.client();
    let compositor = w.bind("wl_compositor", 4);
    let shell = w.bind("xdg_wm_base", 1);
    let root = w.surface(compositor);
    let xdg = w.id();
    w.words(shell, 2, &[xdg, root]);
    let top = w.id();
    w.words(xdg, 1, &[top]);
    w.words(top, 7, &[120, 90]); // set_max_size
    w.words(root, 6, &[]);
    w.roundtrip(&mut h);
    let initial = w
        .events
        .iter()
        .rev()
        .find(|e| e.object == xdg && e.opcode == 0)
        .expect("initial configure");
    let serial = word(&initial.payload, 0);
    w.words(xdg, 4, &[serial]);
    w.take();
    let buffer = w.shm_buffer(120, 90);
    w.attach_commit(root, buffer);
    w.roundtrip(&mut h);
    let size = |w: &Wire| {
        w.events
            .iter()
            .rev()
            .find(|e| e.object == top && e.opcode == 0)
            .map(|e| (word(&e.payload, 0), word(&e.payload, 4)))
    };
    assert_eq!(size(&w), Some((120, 90)));
    let ack = |w: &mut Wire| {
        if let Some(e) = w
            .events
            .iter()
            .rev()
            .find(|e| e.object == xdg && e.opcode == 0)
        {
            let serial = word(&e.payload, 0);
            w.words(xdg, 4, &[serial]);
        }
        w.take();
    };
    ack(&mut w);
    // A requested change alone must not affect the grid before wl_surface.commit.
    w.words(top, 7, &[0, 0]);
    w.words(top, 8, &[900, 700]);
    w.roundtrip(&mut h);
    assert_eq!(size(&w), None);
    w.words(root, 6, &[]);
    w.roundtrip(&mut h);
    assert_eq!(
        size(&w),
        Some((0, 0)),
        "impossible minimum must use client-sized fallback"
    );
    ack(&mut w);
    // Once the hints fit again, the grid recovers automatically.
    w.words(top, 8, &[0, 0]);
    w.words(top, 7, &[100, 80]);
    w.words(root, 6, &[]);
    w.roundtrip(&mut h);
    assert_eq!(size(&w), Some((100, 80)));
    ack(&mut w);
    w.words(root, 6, &[]);
    w.roundtrip(&mut h);
    assert_eq!(
        size(&w),
        None,
        "unchanged hints must not trigger redundant configures"
    );
}

#[test]
fn floating_move_requires_origin_serial_and_ends_on_release() {
    use smithay::{
        backend::input::ButtonState,
        input::pointer::{ButtonEvent, MotionEvent},
    };
    let mut h = Harness::new();
    h.state.layout = atelier_config::Layout::Floating;
    h.state.resize(800, 600);
    let (mut w, client) = h.client_with_handle();
    let compositor = w.bind("wl_compositor", 4);
    let shell = w.bind("xdg_wm_base", 1);
    let seat = w.bind("wl_seat", 5);
    let root = w.surface(compositor);
    let xdg = w.id();
    w.words(shell, 2, &[xdg, root]);
    let top = w.id();
    w.words(xdg, 1, &[top]);
    w.words(root, 6, &[]);
    w.roundtrip(&mut h);
    let serial = word(
        &w.events
            .iter()
            .rev()
            .find(|e| e.object == xdg && e.opcode == 0)
            .unwrap()
            .payload,
        0,
    );
    w.words(xdg, 4, &[serial]);
    let buffer = w.shm_buffer(100, 80);
    w.attach_commit(root, buffer);
    w.roundtrip(&mut h);
    let surface = client
        .object_from_protocol_id(&h.display.handle(), root)
        .unwrap();
    let window = h.state.window_for_surface(&surface).unwrap();
    let origin = h.state.space.element_location(&window).unwrap();
    let pointer = h.state.seat.get_pointer().unwrap();
    let serial = SERIAL_COUNTER.next_serial();
    let start = (f64::from(origin.x) + 5.0, f64::from(origin.y) + 5.0);
    pointer.motion(
        &mut h.state,
        Some((surface.clone(), origin.to_f64())),
        &MotionEvent {
            location: start.into(),
            serial,
            time: 1,
        },
    );
    pointer.button(
        &mut h.state,
        &ButtonEvent {
            button: 272,
            state: ButtonState::Pressed,
            serial,
            time: 2,
        },
    );
    let raw: u32 = serial.into();
    w.words(top, 5, &[seat, raw.wrapping_add(1)]);
    w.roundtrip(&mut h);
    assert!(pointer.current_focus().is_some());
    w.words(top, 5, &[seat, raw]);
    w.roundtrip(&mut h);
    assert!(pointer.current_focus().is_none());
    pointer.motion(
        &mut h.state,
        None,
        &MotionEvent {
            location: (start.0 + 40.0, start.1 + 30.0).into(),
            serial: SERIAL_COUNTER.next_serial(),
            time: 3,
        },
    );
    assert_eq!(
        h.state.space.element_location(&window),
        Some((origin.x + 40, origin.y + 30).into())
    );
    pointer.button(
        &mut h.state,
        &ButtonEvent {
            button: 272,
            state: ButtonState::Released,
            serial: SERIAL_COUNTER.next_serial(),
            time: 4,
        },
    );
    assert!(!pointer.is_grabbed());
    pointer.motion(
        &mut h.state,
        None,
        &MotionEvent {
            location: (start.0 + 80.0, start.1 + 60.0).into(),
            serial: SERIAL_COUNTER.next_serial(),
            time: 5,
        },
    );
    assert_eq!(
        h.state.space.element_location(&window),
        Some((origin.x + 40, origin.y + 30).into())
    );
}

fn workspace_test_window(h: &mut Harness) -> (Wire, smithay::desktop::Window, u32, u32) {
    let (mut w, client) = h.client_with_handle();
    let compositor = w.bind("wl_compositor", 4);
    let shell = w.bind("xdg_wm_base", 1);
    let root = w.surface(compositor);
    let xdg = w.id();
    w.words(shell, 2, &[xdg, root]);
    let top = w.id();
    w.words(xdg, 1, &[top]);
    w.words(root, 6, &[]);
    w.roundtrip(h);
    let serial = word(
        &w.events
            .iter()
            .rev()
            .find(|e| e.object == xdg && e.opcode == 0)
            .unwrap()
            .payload,
        0,
    );
    w.words(xdg, 4, &[serial]);
    let buffer = w.shm_buffer(100, 80);
    w.attach_commit(root, buffer);
    w.roundtrip(h);
    let surface = client
        .object_from_protocol_id(&h.display.handle(), root)
        .unwrap();
    let window = h.state.window_for_surface(&surface).unwrap();
    (w, window, top, xdg)
}

#[test]
fn workspace_switch_restores_remembered_focus_not_incidental_stacking() {
    let mut h = Harness::new();
    h.state.resize(800, 600);
    let (_a, first, _, _) = workspace_test_window(&mut h);
    let (_b, second, _, _) = workspace_test_window(&mut h);
    h.state
        .focus(Some(first.clone()), SERIAL_COUNTER.next_serial());
    h.state.space.raise_element(&second, false);
    assert_eq!(h.state.focused.as_ref(), Some(&first));
    h.state
        .select_workspace(1, false, SERIAL_COUNTER.next_serial());
    assert!(h.state.space.elements().next().is_none());
    assert!(h.state.focused.is_none());
    h.state
        .select_workspace(0, false, SERIAL_COUNTER.next_serial());
    assert_eq!(h.state.focused.as_ref(), Some(&first));
    assert_eq!(h.state.active_workspace(), 0);
    assert_eq!(h.state.space.elements().count(), 2);
}

#[test]
fn moving_window_preserves_task_identity_and_floating_position() {
    let mut h = Harness::new();
    h.state.resize(800, 600);
    let (_a, first, _, _) = workspace_test_window(&mut h);
    let (_b, second, _, _) = workspace_test_window(&mut h);
    let id = h
        .state
        .task_ids
        .iter()
        .find(|(w, _)| w == &second)
        .unwrap()
        .1;
    let position = h.state.space.element_location(&second).unwrap();
    h.state
        .select_workspace(2, true, SERIAL_COUNTER.next_serial());
    assert_eq!(h.state.active_workspace(), 0);
    assert_eq!(h.state.focused.as_ref(), Some(&first));
    assert!(h.state.space.element_location(&second).is_none());
    let snapshot = h.state.task_inventory([1; 16]);
    assert_eq!(
        snapshot
            .windows
            .iter()
            .find(|w| w.id == id)
            .unwrap()
            .workspace,
        3
    );
    h.state
        .select_workspace(2, false, SERIAL_COUNTER.next_serial());
    assert_eq!(h.state.focused.as_ref(), Some(&second));
    assert_eq!(h.state.space.element_location(&second), Some(position));
    assert_eq!(
        h.state
            .task_ids
            .iter()
            .find(|(w, _)| w == &second)
            .unwrap()
            .1,
        id
    );
}
