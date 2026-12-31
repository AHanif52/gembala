//! FR-123, SEC-45: the encrypted link between Gembala Mobile and a daemon, used by both ends so they can't drift apart.
//!
//! Noise IK over any byte stream: the phone knows the machine's static key from the code it scanned, the machine knows
//! the phone's from pairing. Everything after the handshake is encrypted and ordered, so a local process that gets in
//! the middle of the loopback hop can neither read nor change it. Frames are `u16 length || ciphertext`; the first
//! plaintext byte says whether the message goes on in the next frame.

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use snow::{Builder, HandshakeState, StatelessTransportState};
use std::io::{self, Read, Write};
use std::sync::Arc;

const PATTERN: &str = "Noise_IK_25519_ChaChaPoly_SHA256";
/// Part of the handshake hash: another protocol version never gets past the first message
const PROLOGUE: &[u8] = b"gembala-mobile-v1";
const TAG: usize = 16;
const CHUNK: usize = 65535 - TAG - 1;

fn bad(e: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e.to_string())
}

/// (private, public), 32 bytes each
pub fn keypair() -> io::Result<(Vec<u8>, Vec<u8>)> {
    let k = Builder::new(PATTERN.parse().map_err(bad)?).generate_keypair().map_err(bad)?;
    Ok((k.private, k.public))
}

/// The public half of a stored private key
pub fn public(private: &[u8]) -> Option<Vec<u8>> {
    use snow::resolvers::{CryptoResolver, DefaultResolver};
    let mut dh = DefaultResolver.resolve_dh(&snow::params::DHChoice::Curve25519)?;
    (private.len() == 32).then(|| dh.set(private))?;
    Some(dh.pubkey().to_vec())
}

pub fn encode(key: &[u8]) -> String {
    B64.encode(key)
}

pub fn decode(key: &str) -> Option<Vec<u8>> {
    B64.decode(key).ok().filter(|k| k.len() == 32)
}

fn write_frame(w: &mut impl Write, b: &[u8]) -> io::Result<()> {
    let mut out = Vec::with_capacity(b.len() + 2);
    out.extend_from_slice(&u16::try_from(b.len()).map_err(bad)?.to_be_bytes());
    out.extend_from_slice(b);
    w.write_all(&out)?;
    w.flush()
}

fn read_frame(r: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut n = [0u8; 2];
    r.read_exact(&mut n)?;
    let mut b = vec![0u8; u16::from_be_bytes(n) as usize];
    r.read_exact(&mut b)?;
    Ok(b)
}

/// Sending half; one owner, so the nonce can't repeat
pub struct Tx(Arc<StatelessTransportState>, u64);
/// Receiving half
pub struct Rx(Arc<StatelessTransportState>, u64);

impl Tx {
    pub fn send(&mut self, w: &mut impl Write, text: &str) -> io::Result<()> {
        let b = text.as_bytes();
        let mut at = 0;
        loop {
            let end = (at + CHUNK).min(b.len());
            let mut plain = Vec::with_capacity(end - at + 1);
            plain.push(u8::from(end < b.len()));
            plain.extend_from_slice(&b[at..end]);
            let mut out = vec![0u8; plain.len() + TAG];
            let n = self.0.write_message(self.1, &plain, &mut out).map_err(bad)?;
            self.1 += 1;
            write_frame(w, &out[..n])?;
            at = end;
            if at == b.len() {
                return Ok(());
            }
        }
    }
}

impl Rx {
    /// One message of at most `cap` bytes; more = error, the caller drops the connection
    pub fn recv(&mut self, r: &mut impl Read, cap: usize) -> io::Result<String> {
        let mut msg = Vec::new();
        loop {
            let c = read_frame(r)?;
            let mut plain = vec![0u8; c.len()];
            let n = self.0.read_message(self.1, &c, &mut plain).map_err(bad)?;
            self.1 += 1;
            let (more, body) = plain[..n].split_first().ok_or_else(|| bad("empty frame"))?;
            if msg.len() + body.len() > cap {
                return Err(bad("message too long"));
            }
            msg.extend_from_slice(body);
            if *more == 0 {
                return String::from_utf8(msg).map_err(bad);
            }
        }
    }
}

pub struct Link {
    pub tx: Tx,
    pub rx: Rx,
    /// the other end's static public key, proven by the handshake
    pub peer: Vec<u8>,
    /// four words both ends compute from this very handshake (pairing: the user compares them)
    pub words: [&'static str; 4],
}

fn finish(h: HandshakeState) -> io::Result<Link> {
    let peer = h.get_remote_static().ok_or_else(|| bad("no peer key"))?.to_vec();
    let hash = h.get_handshake_hash();
    let words = std::array::from_fn(|i| WORDS[hash[i] as usize % WORDS.len()]);
    let t = Arc::new(h.into_stateless_transport_mode().map_err(bad)?);
    Ok(Link { tx: Tx(t.clone(), 0), rx: Rx(t, 0), peer, words })
}

/// Phone side
pub fn connect(s: &mut (impl Read + Write), private: &[u8], machine: &[u8]) -> io::Result<Link> {
    let mut h = Builder::new(PATTERN.parse().map_err(bad)?)
        .prologue(PROLOGUE).map_err(bad)?
        .local_private_key(private).map_err(bad)?
        .remote_public_key(machine).map_err(bad)?
        .build_initiator().map_err(bad)?;
    let mut b = [0u8; 256];
    let n = h.write_message(&[], &mut b).map_err(bad)?;
    write_frame(s, &b[..n])?;
    let r = read_frame(s)?;
    h.read_message(&r, &mut b).map_err(bad)?;
    finish(h)
}

/// Machine side. `peer` is who holds the phone key, but a replayed first message gets this far too: nothing may be
/// trusted or answered until the first `recv` succeeds, which only the real key holder can produce.
pub fn accept(s: &mut (impl Read + Write), private: &[u8]) -> io::Result<Link> {
    let mut h = Builder::new(PATTERN.parse().map_err(bad)?)
        .prologue(PROLOGUE).map_err(bad)?
        .local_private_key(private).map_err(bad)?
        .build_responder().map_err(bad)?;
    let m = read_frame(s)?;
    if m.len() > 256 {
        return Err(bad("handshake too long"));
    }
    let mut b = [0u8; 256];
    h.read_message(&m, &mut b).map_err(bad)?;
    let n = h.write_message(&[], &mut b).map_err(bad)?;
    write_frame(s, &b[..n])?;
    finish(h)
}

/// What the code on the Mac carries. The one-time `code` is only ever here: on the UI channel and in the phone's camera.
#[derive(Clone, Debug, PartialEq)]
pub struct Invite {
    pub host: String,
    pub port: u16,
    pub key: Vec<u8>,
    pub code: String,
    pub name: String,
}

const SCHEME: &str = "gembala://pair?";

impl Invite {
    pub fn url(&self) -> String {
        format!("{SCHEME}h={}&p={}&k={}&c={}&n={}", self.host, self.port, encode(&self.key), self.code, B64.encode(&self.name))
    }

    pub fn parse(url: &str) -> Option<Invite> {
        let q = url.trim().strip_prefix(SCHEME)?;
        let get = |k: &str| q.split('&').find_map(|kv| kv.split_once('=').filter(|(x, _)| *x == k).map(|(_, v)| v));
        let host = get("h")?.to_string();
        let ok = !host.is_empty() && host.len() <= 253 && host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':'));
        let code = get("c")?.to_string();
        (ok && !code.is_empty() && code.len() <= 64).then_some(())?;
        let name = String::from_utf8(B64.decode(get("n")?).ok()?).ok()?;
        Some(Invite { host, port: get("p")?.parse().ok().filter(|p| *p != 0)?, key: decode(get("k")?)?, code, name: name.chars().filter(|c| !c.is_control()).take(64).collect() })
    }
}

/// 128 short everyday words, easy to compare out loud. Order is part of the protocol: never reorder, only with a new PROLOGUE.
pub const WORDS: [&str; 128] = [
    "rumput", "bukit", "kabut", "lonceng", "domba", "tongkat", "padang", "sungai", "awan", "bintang", "bulan", "hujan", "angin", "batu", "pasir", "ombak",
    "pantai", "gunung", "lembah", "danau", "hutan", "daun", "bunga", "akar", "pohon", "ranting", "buah", "biji", "madu", "susu", "roti", "keju",
    "garam", "gula", "teh", "kopi", "nasi", "ikan", "ayam", "bebek", "kuda", "sapi", "kucing", "kelinci", "rusa", "gajah", "harimau", "singa",
    "burung", "elang", "merpati", "lebah", "semut", "kupu", "kura", "katak", "pintu", "jendela", "atap", "lantai", "meja", "kursi", "lampu", "lilin",
    "buku", "pena", "kertas", "peta", "kunci", "gembok", "tali", "jarum", "benang", "topi", "sepatu", "baju", "payung", "tas", "cincin", "kaca",
    "perahu", "kereta", "sepeda", "roda", "jembatan", "jalan", "pasar", "kota", "desa", "ladang", "sawah", "kebun", "pagar", "menara", "sumur", "tenda",
    "gitar", "suling", "gendang", "piano", "lagu", "tari", "layang", "bola", "catur", "dadu", "emas", "perak", "besi", "kayu", "bambu", "tembaga",
    "merah", "biru", "hijau", "kuning", "putih", "hitam", "ungu", "cokelat", "pagi", "siang", "sore", "malam", "timur", "barat", "utara", "selatan",
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};
    use std::thread;

    fn pair() -> (TcpStream, TcpStream) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let a = TcpStream::connect(l.local_addr().unwrap()).unwrap();
        (a, l.accept().unwrap().0)
    }

    #[test]
    fn both_ends_agree_and_long_messages_pass() {
        let ((mk, mp), (pk, pp)) = (keypair().unwrap(), keypair().unwrap());
        assert_eq!(public(&mk), Some(mp.clone()));
        let (mut a, mut b) = pair();
        let long = "é".repeat(200_000);
        let want = long.clone();
        let t = thread::spawn(move || {
            let mut l = accept(&mut b, &mk).unwrap();
            assert_eq!(l.rx.recv(&mut b, 1 << 20).unwrap(), want);
            l.tx.send(&mut b, "").unwrap();
            l.tx.send(&mut b, "ok").unwrap();
            (l.peer, l.words)
        });
        let mut l = connect(&mut a, &pk, &mp).unwrap();
        l.tx.send(&mut a, &long).unwrap();
        assert_eq!(l.rx.recv(&mut a, 10).unwrap(), "");
        assert_eq!(l.rx.recv(&mut a, 10).unwrap(), "ok");
        let (peer, words) = t.join().unwrap();
        assert_eq!((peer, words), (pp, l.words));
        assert_eq!(l.peer, mp);
    }

    /// A phone expecting another machine, a tampered frame and an oversized message all end the connection.
    #[test]
    fn wrong_machine_tampering_and_size_are_refused() {
        let ((mk, mp), (other, op), (pk, _)) = (keypair().unwrap(), keypair().unwrap(), keypair().unwrap());
        let (mut a, mut b) = pair();
        let t = thread::spawn(move || accept(&mut b, &other).is_err());
        assert!(connect(&mut a, &pk, &mp).is_err());
        assert!(t.join().unwrap());
        assert_ne!(mp, op);

        let (mut a, mut b) = pair();
        let t = thread::spawn(move || {
            let mut l = accept(&mut b, &mk).unwrap();
            let first = l.rx.recv(&mut b, 4).is_err();
            (first, l.rx.recv(&mut b, 1 << 10).is_err())
        });
        let mut l = connect(&mut a, &pk, &mp).unwrap();
        l.tx.send(&mut a, "too long").unwrap();
        let mut buf = Vec::new();
        l.tx.send(&mut buf, "hi").unwrap();
        *buf.last_mut().unwrap() ^= 1;
        a.write_all(&buf).unwrap();
        assert_eq!(t.join().unwrap(), (true, true));
    }

    #[test]
    fn invite_round_trip_and_junk() {
        let i = Invite { host: "100.64.0.1".into(), port: 47600, key: vec![7; 32], code: "ABC".into(), name: "Mac kantor & é".into() };
        assert_eq!(Invite::parse(&i.url()), Some(i.clone()));
        for bad in ["", "https://x", "gembala://pair?h=a", &i.url().replace("100.64.0.1", "a/b"), &i.url().replace("p=47600", "p=0"), &i.url().replace("k=", "k=A")] {
            assert_eq!(Invite::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn words_are_distinct() {
        assert_eq!(WORDS.iter().collect::<std::collections::HashSet<_>>().len(), WORDS.len());
    }
}
