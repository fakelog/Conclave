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
}
