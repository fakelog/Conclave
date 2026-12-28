//! Minimal owned, bounded PipeWire node identity and link projection.
use crate::local_socket::PeerPin;
use pipewire::{registry::GlobalObject, spa::utils::dict::DictRef, types::ObjectType};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const MAX_GLOBALS: usize = 4096;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SinkPin {
    pub peer: PeerPin,
    pub cookie: u32,
    pub node: u32,
    pub serial: u64,
    pub name: String,
    pub label: String,
    pub device: Option<u32>,
    pub device_serial: Option<u64>,
}
#[derive(Default)]
pub struct Graph {
    objects: BTreeMap<u32, Entry>,
    pub invalid: bool,
}
#[derive(Clone, Debug)]
struct Entry {
    kind: ObjectType,
    props: BTreeMap<String, String>,
}
fn text(p: &BTreeMap<String, String>, k: &str) -> Option<String> {
    p.get(k).cloned()
}
fn strval<'a>(p: &'a BTreeMap<String, String>, k: &str) -> Option<&'a str> {
    p.get(k).map(String::as_str)
}
fn int<T: std::str::FromStr>(p: &BTreeMap<String, String>, k: &str) -> Option<T> {
    strval(p, k)?.parse().ok()
}
impl Graph {
    pub fn observe(&mut self, g: &GlobalObject<&DictRef>) {
        if self.objects.len() >= MAX_GLOBALS && !self.objects.contains_key(&g.id) {
            self.invalid = true;
            return;
        }
        // Retain only recognized graph identity fields, never arbitrary values.
        let keys = [
            "object.serial",
            "node.name",
            "node.description",
            "node.nick",
            "media.class",
            "device.id",
            "device.api",
            "device.name",
            "factory.name",
            "object.path",
            "link.output.node",
            "link.input.node",
        ];
        let mut p = BTreeMap::new();
        if let Some(props) = g.props {
            for key in keys {
                if let Some(value) = props.get(key)
                    && value.len() <= 256
                    && !value.chars().any(char::is_control)
                {
                    p.insert(key.to_owned(), value.to_owned());
                }
            }
        }
        match g.type_ {
            ObjectType::Node | ObjectType::Device | ObjectType::Link => {
                self.objects.insert(
                    g.id,
                    Entry {
                        kind: g.type_.clone(),
                        props: p,
                    },
                );
            }
            _ => {}
        }
    }
    pub fn remove(&mut self, id: u32) {
        self.objects.remove(&id);
    }
    pub fn sinks(&self, peer: &PeerPin, cookie: u32, fixture: bool) -> Vec<SinkPin> {
        if self.invalid {
            return vec![];
        }
        self.objects
            .iter()
            .filter_map(|(&id, e)| {
                let p = &e.props;
                if e.kind != ObjectType::Node || strval(p, "media.class") != Some("Audio/Sink") {
                    return None;
                }
                let serial = int::<u64>(p, "object.serial")?;
                if serial == 0 {
                    return None;
                }
                let name = text(p, "node.name")?;
                let label = text(p, "node.description")
                    .or_else(|| text(p, "node.nick"))
                    .unwrap_or_else(|| name.clone());
                // Explicit production profile: real local ALSA Device as observed
                // through PipeWire, not ALSA client plugins or virtual/network sinks.
                let device = int::<u32>(p, "device.id");
                let physical = device.and_then(|id| self.objects.get(&id)).filter(|d| {
                    d.kind == ObjectType::Device
                        && strval(&d.props, "device.api") == Some("alsa")
                        && strval(&d.props, "device.name")
                            .is_some_and(|s| s.starts_with("alsa_card."))
                });
                let device_serial = physical.and_then(|d| int::<u64>(&d.props, "object.serial"));
                let local =
                    name.starts_with("alsa_output.") && device_serial.is_some_and(|s| s != 0);
                let null_fixture =
                    fixture && cfg!(feature = "fixture-null") && name == "conclave-fixture-null";
                if (fixture && !null_fixture) || (!fixture && !local) {
                    return None;
                }
                Some(SinkPin {
                    peer: peer.clone(),
                    cookie,
                    node: id,
                    serial,
                    name,
                    label,
                    device,
                    device_serial,
                })
            })
            .take(32)
            .collect()
    }
    pub fn exact_sink(&self, pin: &SinkPin, fixture: bool) -> bool {
        self.sinks(&pin.peer, pin.cookie, fixture)
            .iter()
            .any(|s| s == pin)
    }
    /// At least one link from the playback stream, all to the reviewed node.
    /// No claim acoustic output; the same-user host daemon remains trusted.
    pub fn linked_only_to(&self, stream: u32, sink: u32) -> bool {
        self.linked_only_to_count(stream, sink, 1)
    }
    pub fn linked_only_to_count(&self, stream: u32, sink: u32, minimum: usize) -> bool {
        if self.invalid || minimum == 0 {
            return false;
        }
        let mut found = 0;
        for e in self.objects.values() {
            if e.kind == ObjectType::Link
                && int::<u32>(&e.props, "link.output.node") == Some(stream)
            {
                if int::<u32>(&e.props, "link.input.node") != Some(sink) {
                    return false;
                }
                found += 1;
            }
        }
        found >= minimum
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn put(g: &mut Graph, id: u32, kind: ObjectType, props: &[(&str, &str)]) {
        g.objects.insert(
            id,
            Entry {
                kind,
                props: props
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            },
        );
    }
    #[test]
    fn exact_physical_sink_and_link() {
        let peer = PeerPin {
            uid: 1,
            pid: 2,
            socket_dev: 3,
            socket_ino: 4,
        };
        let mut g = Graph::default();
        put(
            &mut g,
            1,
            ObjectType::Device,
            &[
                ("device.api", "alsa"),
                ("device.name", "alsa_card.test"),
                ("object.serial", "101"),
            ],
        );
        put(
            &mut g,
            2,
            ObjectType::Node,
            &[
                ("media.class", "Audio/Sink"),
                ("node.name", "alsa_output.test"),
                ("device.id", "1"),
                ("object.serial", "102"),
            ],
        );
        put(
            &mut g,
            3,
            ObjectType::Node,
            &[
                ("media.class", "Audio/Sink"),
                ("node.name", "network.test"),
                ("object.serial", "103"),
            ],
        );
        let sinks = g.sinks(&peer, 5, false);
        assert_eq!(sinks.len(), 1);
        assert!(g.exact_sink(&sinks[0], false));
        assert!(!g.linked_only_to(4, 2));
        put(
            &mut g,
            5,
            ObjectType::Link,
            &[("link.output.node", "4"), ("link.input.node", "2")],
        );
        assert!(g.linked_only_to(4, 2));
        assert!(!g.linked_only_to_count(4, 2, 2));
        put(
            &mut g,
            7,
            ObjectType::Link,
            &[("link.output.node", "4"), ("link.input.node", "2")],
        );
        assert!(g.linked_only_to_count(4, 2, 2));
        put(
            &mut g,
            6,
            ObjectType::Link,
            &[("link.output.node", "4"), ("link.input.node", "3")],
        );
        assert!(!g.linked_only_to(4, 2));
        g.remove(6);
        g.remove(1);
        assert!(!g.exact_sink(&sinks[0], false));
    }
}
