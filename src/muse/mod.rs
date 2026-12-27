//! Meta Muse native transport foundations. No live gateway or handshake is
//! enabled yet. The audited protocol boundary is deliberately split between
//! a bounded protobuf codec, authenticated record transport, and future
//! verified session establishment.
pub mod chat;
pub mod handshake;
pub mod proto;
pub mod transport;
