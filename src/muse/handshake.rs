//! Noise_XX_25519_AESGCM_SHA256 handshake profile for a personal Muse VM.
//! Uses the reviewed upstream Snow library; never implements DH or the Noise
//! transcript by hand. A trusted responder-key pin and an independent caller
//! attestation verifier are required before message 3 or transport creation.
//! Confidential-VM Owner RV challenges are refused. There is no production
//! attestation verifier or live network path yet.
use super::{proto, transport::Transport};
use crate::{Error, Result};
use snow::{
    Builder, HandshakeState,
    params::NoiseParams,
    resolvers::{DefaultResolver, FallbackResolver, RingResolver},
};
use zeroize::Zeroizing;

const PATTERN: &str = "Noise_XX_25519_AESGCM_SHA256";
const MAX_HANDSHAKE: usize = 65535;
fn builder<'a>() -> Result<Builder<'a>> {
    let params: NoiseParams = PATTERN.parse().map_err(|_| Error::Protocol)?;
    Ok(Builder::with_resolver(
        params,
        Box::new(FallbackResolver::new(
            Box::new(RingResolver),
            Box::new(DefaultResolver),
        )),
    ))
}
fn owner_challenge(payload: &[u8]) -> bool {
    let Ok(f) = proto::decode(payload) else {
        return false;
    };
    proto::bytes(&f, 1).ok().flatten().is_some()
        && matches!(proto::uint(&f, 2).ok().flatten(), Some(1 | 2))
        && proto::bytes(&f, 3)
            .ok()
            .flatten()
            .is_some_and(|x| x.len() == 32)
}
pub struct Evidence<'a> {
    pub responder_static: &'a [u8; 32],
    pub freshness_nonce: &'a [u8; 32],
    pub attestation: &'a [u8],
    pub handshake_hash: &'a [u8],
}
pub trait AttestationVerifier {
    fn verify(&self, evidence: Evidence<'_>) -> Result<()>;
}
pub struct Initiator {
    state: HandshakeState,
    expected: [u8; 32],
    nonce: [u8; 32],
}
pub struct AwaitingVerification {
    state: HandshakeState,
    expected: [u8; 32],
    nonce: [u8; 32],
    attestation: Zeroizing<Vec<u8>>,
}
impl Initiator {
    /// Caller must obtain the responder public-key pin through a trusted
    /// external source. An unpinned first-contact handshake is not supported.
    pub fn start(expected_responder_static: [u8; 32]) -> Result<(Self, Vec<u8>)> {
        if expected_responder_static == [0; 32] {
            return Err(Error::Invalid("Muse responder pin"));
        }
        let b = builder()?;
        let pair = b.generate_keypair().map_err(|_| Error::Local)?;
        let private = Zeroizing::new(pair.private);
        let mut state = b
            .local_private_key(&private)
            .map_err(|_| Error::Protocol)?
            .build_initiator()
            .map_err(|_| Error::Protocol)?;
        let mut nonce = [0; 32];
        getrandom::fill(&mut nonce).map_err(|_| Error::Local)?;
        let mut w = proto::Writer::new();
        w.bytes(1, &nonce)?;
        let mut out = vec![0; MAX_HANDSHAKE];
        let n = state
            .write_message(&w.finish(), &mut out)
            .map_err(|_| Error::Protocol)?;
        out.truncate(n);
        Ok((
            Self {
                state,
                expected: expected_responder_static,
                nonce,
            },
            out,
        ))
    }
    pub fn receive_message2(mut self, msg: &[u8]) -> Result<AwaitingVerification> {
        if msg.is_empty() || msg.len() > MAX_HANDSHAKE {
            return Err(Error::Protocol);
        }
        let mut payload = Zeroizing::new(vec![0; MAX_HANDSHAKE]);
        let n = self
            .state
            .read_message(msg, &mut payload)
            .map_err(|_| Error::Protocol)?;
        payload.truncate(n);
        if self.state.get_remote_static() != Some(self.expected.as_slice()) {
            return Err(Error::Protocol);
        }
        if owner_challenge(&payload) {
            return Err(Error::Unsupported);
        }
        if payload.is_empty() {
            return Err(Error::Protocol);
        }
        Ok(AwaitingVerification {
            state: self.state,
            expected: self.expected,
            nonce: self.nonce,
            attestation: payload,
        })
    }
}
impl AwaitingVerification {
    /// Consumes the handshaker. A verifier rejection cannot be retried with
    /// the same state. There is no permissive/default verifier.
    pub fn finish(mut self, verifier: &impl AttestationVerifier) -> Result<(Vec<u8>, Transport)> {
        verifier.verify(Evidence {
            responder_static: &self.expected,
            freshness_nonce: &self.nonce,
            attestation: &self.attestation,
            handshake_hash: self.state.get_handshake_hash(),
        })?;
        let mut msg = vec![0; MAX_HANDSHAKE];
        let n = self
            .state
            .write_message(&[], &mut msg)
            .map_err(|_| Error::Protocol)?;
        msg.truncate(n);
        if !self.state.is_handshake_finished() {
            return Err(Error::Protocol);
        }
        let state = self
            .state
            .into_transport_mode()
            .map_err(|_| Error::Protocol)?;
        Ok((msg, Transport::from_verified_noise(state)))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::muse::transport::Request;
    struct FixtureVerifier {
        nonce: [u8; 32],
        expected: [u8; 32],
    }
    impl AttestationVerifier for FixtureVerifier {
        fn verify(&self, e: Evidence<'_>) -> Result<()> {
            if e.freshness_nonce != &self.nonce
                || e.responder_static != &self.expected
                || e.attestation != b"fixture-attestation"
                || e.handshake_hash.len() != 32
            {
                return Err(Error::Protocol);
            }
            Ok(())
        }
    }
    struct Reject;
    impl AttestationVerifier for Reject {
        fn verify(&self, _: Evidence<'_>) -> Result<()> {
            Err(Error::Protocol)
        }
    }
    fn peer() -> (HandshakeState, [u8; 32]) {
        let b = builder().unwrap();
        let keys = b.generate_keypair().unwrap();
        let public: [u8; 32] = keys.public.try_into().unwrap();
        let private = Zeroizing::new(keys.private);
        (
            b.local_private_key(&private)
                .unwrap()
                .build_responder()
                .unwrap(),
            public,
        )
    }
    fn exchange(
        peer: &mut HandshakeState,
        first: &[u8],
        attestation: &[u8],
    ) -> ([u8; 32], Vec<u8>) {
        let mut buf = vec![0; MAX_HANDSHAKE];
        let n = peer.read_message(first, &mut buf).unwrap();
        let f = proto::decode(&buf[..n]).unwrap();
        let nonce = proto::bytes(&f, 1).unwrap().unwrap().try_into().unwrap();
        let n = peer.write_message(attestation, &mut buf).unwrap();
        buf.truncate(n);
        (nonce, buf)
    }
    #[test]
    fn actual_noise_xx_peer_and_verified_record() {
        let (mut peer, pin) = peer();
        let (initiator, first) = Initiator::start(pin).unwrap();
        let (nonce, second) = exchange(&mut peer, &first, b"fixture-attestation");
        let awaiting = initiator.receive_message2(&second).unwrap();
        let (third, mut transport) = awaiting
            .finish(&FixtureVerifier {
                nonce,
                expected: pin,
            })
            .unwrap();
        let mut payload = vec![0; MAX_HANDSHAKE];
        assert_eq!(peer.read_message(&third, &mut payload).unwrap(), 0);
        let mut peer = peer.into_transport_mode().unwrap();
        let (_, frames) = transport.request(Request::ListSessions).unwrap();
        let n = peer.read_message(&frames[0], &mut payload).unwrap();
        let fields = proto::decode(&payload[..n]).unwrap();
        assert_eq!(proto::uint(&fields, 3).unwrap(), Some(1));
    }
    #[test]
    fn wrong_pin_rejected_attestation_and_owner_challenge() {
        let (mut peer_state, _pin) = peer();
        let (init, first) = Initiator::start([99; 32]).unwrap();
        let (_, second) = exchange(&mut peer_state, &first, b"fixture-attestation");
        assert!(init.receive_message2(&second).is_err());
        let (mut peer_state, pin) = peer();
        let (init, first) = Initiator::start(pin).unwrap();
        let (_, second) = exchange(&mut peer_state, &first, b"fixture-attestation");
        assert!(
            init.receive_message2(&second)
                .unwrap()
                .finish(&Reject)
                .is_err()
        );
        let (mut peer_state, pin) = peer();
        let (init, first) = Initiator::start(pin).unwrap();
        let mut challenge = proto::Writer::new();
        challenge
            .bytes(1, b"attest")
            .unwrap()
            .uint(2, 1)
            .unwrap()
            .bytes(3, &[1; 32])
            .unwrap();
        let (_, second) = exchange(&mut peer_state, &first, &challenge.finish());
        assert!(matches!(
            init.receive_message2(&second),
            Err(Error::Unsupported)
        ));
    }
    #[test]
    fn noise_and_daemon_request_over_actual_loopback_websocket() {
        use crate::{
            muse::{chat, transport::Inbound},
            websocket::{Endpoint, Incoming, Socket},
        };
        use std::{net::TcpListener, thread, time::Duration};
        use tungstenite::Message;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (mut peer, pin) = peer();
        let server = thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            tcp.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut ws =
                tungstenite::accept_with_config(tcp, Some(crate::websocket::config())).unwrap();
            let first = ws.read().unwrap().into_data();
            let (nonce, second) = exchange(&mut peer, &first, b"fixture-attestation");
            ws.send(Message::Binary(second.into())).unwrap();
            let third = ws.read().unwrap().into_data();
            let mut buf = vec![0; MAX_HANDSHAKE];
            assert_eq!(peer.read_message(&third, &mut buf).unwrap(), 0);
            let mut peer = peer.into_transport_mode().unwrap();
            let request = ws.read().unwrap().into_data();
            let n = peer.read_message(&request, &mut buf).unwrap();
            let chunk = proto::decode(&buf[..n]).unwrap();
            let envelope = proto::decode(proto::bytes(&chunk, 4).unwrap().unwrap()).unwrap();
            let frame = proto::decode(proto::bytes(&envelope, 2).unwrap().unwrap()).unwrap();
            let stream = proto::uint(&frame, 1).unwrap().unwrap();
            let app = proto::decode(proto::bytes(&frame, 2).unwrap().unwrap()).unwrap();
            assert_eq!(
                proto::bytes(&app, 2).unwrap(),
                Some(b"/api/session/list".as_slice())
            );
            let mut r = proto::Writer::new();
            r.uint(1, 200)
                .unwrap()
                .bytes(3, br#"{"sessions":[{"id":"s","title":"Fixture"}]}"#)
                .unwrap()
                .uint(4, 1)
                .unwrap();
            let mut sf = proto::Writer::new();
            sf.uint(1, stream).unwrap().bytes(3, &r.finish()).unwrap();
            let mut sr = proto::Writer::new();
            sr.bytes(1, &sf.finish()).unwrap();
            let mut wrapper = proto::Writer::new();
            wrapper
                .uint(1, 33)
                .unwrap()
                .uint(2, 0)
                .unwrap()
                .uint(3, 1)
                .unwrap()
                .bytes(4, &sr.finish())
                .unwrap();
            let n = peer.write_message(&wrapper.finish(), &mut buf).unwrap();
            ws.send(Message::Binary(buf[..n].to_vec().into())).unwrap();
            nonce
        });
        let mut ws = Socket::connect(Endpoint::loopback(addr), None).unwrap();
        let (init, first) = Initiator::start(pin).unwrap();
        ws.send_binary(first).unwrap();
        let Incoming::Binary(second) = ws.read().unwrap() else {
            panic!("binary handshake")
        };
        let awaiting = init.receive_message2(&second).unwrap();
        // Local synthetic verifier only. The server-side nonce is compared
        // after join; the production verifier remains intentionally absent.
        struct Local;
        impl AttestationVerifier for Local {
            fn verify(&self, e: Evidence<'_>) -> Result<()> {
                if e.attestation == b"fixture-attestation" {
                    Ok(())
                } else {
                    Err(Error::Protocol)
                }
            }
        }
        let expected_nonce = awaiting.nonce;
        let (third, mut transport) = awaiting.finish(&Local).unwrap();
        ws.send_binary(third).unwrap();
        let (_, frames) = transport.request(Request::ListSessions).unwrap();
        for frame in frames {
            ws.send_binary(frame).unwrap();
        }
        let Incoming::Binary(response) = ws.read().unwrap() else {
            panic!("binary response")
        };
        let Some(Inbound::Response {
            status: 200,
            body,
            end: true,
            ..
        }) = transport.receive(&response).unwrap()
        else {
            panic!("exact response")
        };
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(chat::sessions(&value).unwrap()[0].title, "Fixture");
        assert_eq!(server.join().unwrap(), expected_nonce);
    }
}
