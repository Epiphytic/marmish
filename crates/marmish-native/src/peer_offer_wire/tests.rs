use nostr::event::{Event, EventBuilder, FinalizeEvent, Tags, UnsignedEvent};
use nostr::nips::nip44::{self, Version as EncryptionVersion};
use nostr::types::Timestamp;
use serde_json::Value;

use super::*;

const CLOCK: u64 = 1_800_000_000;
const EXPIRY: u64 = CLOCK + 86_400;
const CARRIER_CLOCK: u64 = CLOCK - 7000;
const SEAL_CLOCK: u64 = CLOCK + 7000;
const ROUTE: &str = "wss://peer.example/";
const OFFER_HEX: &str = "15151515151515151515151515151515";
const ROOM_HEX: &str = "17171717171717171717171717171717";
const GROUP_HEX: &str = "2323232323232323232323232323232323232323232323232323232323232323";

struct Fixture {
    author: Keys,
    local: Keys,
    carrier: Keys,
    routes: Vec<String>,
}

impl Fixture {
    fn new() -> Self {
        Self {
            author: Keys::generate(),
            local: Keys::generate(),
            carrier: Keys::generate(),
            routes: vec![ROUTE.to_owned()],
        }
    }

    fn recipient_tag(&self) -> Tag {
        Tag::parse(["p", &self.local.public_key().to_hex()]).unwrap()
    }

    fn carrier_tags(&self) -> Vec<Tag> {
        vec![
            self.recipient_tag(),
            Tag::parse(["expiration", "21600"]).unwrap(),
        ]
    }

    fn rumor(&self, body: String, created_at: u64) -> UnsignedEvent {
        let mut rumor = UnsignedEvent {
            id: None,
            pubkey: self.author.public_key(),
            created_at: Timestamp::from_secs(created_at),
            kind: Kind::from(24865),
            tags: Tags::from_list(vec![self.recipient_tag()]),
            content: body,
        };
        rumor.ensure_id();
        rumor
    }

    fn seal(&self, signer: &Keys, raw_rumor: &[u8]) -> Event {
        signed(signer, 13, self.encrypt(signer, raw_rumor), [], SEAL_CLOCK)
    }

    fn encrypt(&self, signer: &Keys, bytes: &[u8]) -> String {
        nip44::encrypt(
            signer.secret_key(),
            &self.local.public_key(),
            bytes,
            EncryptionVersion::V2,
        )
        .unwrap()
    }

    fn wrap_seal(&self, wrapper: &Keys, raw_seal: &[u8]) -> Event {
        signed(
            wrapper,
            7435,
            self.encrypt(wrapper, raw_seal),
            self.carrier_tags(),
            CARRIER_CLOCK,
        )
    }

    fn wrap_rumor(&self, wrapper: &Keys, rumor: &UnsignedEvent) -> Event {
        let seal = self.seal(&self.author, &bytes(rumor));
        self.wrap_seal(wrapper, &bytes(&seal))
    }

    fn frame(&self, body: String, created_at: u64) -> Vec<u8> {
        bytes(&self.wrap_rumor(&self.carrier, &self.rumor(body, created_at)))
    }

    fn standard_frame(&self) -> Vec<u8> {
        self.frame(body(EXPIRY, &self.routes), CLOCK)
    }

    fn open(&self, frame: &[u8], now: u64) -> Result<Offer> {
        open_offer(&self.local, frame, 65_536, None, &self.routes, now)
    }
}

fn signed(
    keys: &Keys,
    kind: u16,
    content: String,
    tags: impl IntoIterator<Item = Tag>,
    created_at: u64,
) -> Event {
    EventBuilder::new(Kind::from(kind), content)
        .tags(tags)
        .custom_created_at(Timestamp::from_secs(created_at))
        .finalize(keys)
        .unwrap()
}

fn bytes(value: &impl Serialize) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

// Construct the historical body independently of the verifier's schema.
fn body(expires_at: u64, relays: &[String]) -> String {
    let relays = serde_json::to_string(relays).unwrap();
    format!(
        r#"{{"v":2,"expires_at":{expires_at},"offer_id":"{OFFER_HEX}","room_id":"{ROOM_HEX}","transport_group_id":"{GROUP_HEX}","relays":{relays}}}"#
    )
}

#[test]
fn accepts_historical_format_with_or_without_inviter_pin() {
    let f = Fixture::new();
    let rumor = f.rumor(body(EXPIRY, &f.routes), CLOCK);
    let first = f.wrap_rumor(&f.carrier, &rumor);
    let second = f.wrap_rumor(&Keys::generate(), &rumor);
    let offer = f.open(&bytes(&first), CLOCK).unwrap();
    let pinned = open_offer(
        &f.local,
        &bytes(&second),
        65_536,
        Some(f.author.public_key()),
        &f.routes,
        CLOCK,
    )
    .unwrap();
    assert_eq!(offer.version, Version::V2);
    assert_eq!(offer.carrier_id, first.id);
    assert_eq!(pinned.carrier_id, second.id);
    assert_ne!(offer.carrier_id, pinned.carrier_id);
    assert_eq!(offer.carrier_created_at, CARRIER_CLOCK);
    assert_eq!(offer.revision, rumor.id.unwrap());
    assert_eq!(offer.revision, pinned.revision);
    assert_eq!(offer.author, f.author.public_key());
    assert_eq!(offer.recipient, f.local.public_key());
    assert_eq!(offer.offer_id, [0x15; 16]);
    assert_eq!(offer.room_id, [0x17; 16]);
    assert_eq!(offer.transport_group_id, [0x23; 32]);
    assert_eq!(offer.relays, f.routes);
    assert_eq!(offer.created_at, CLOCK);
    assert_eq!(offer.expires_at, EXPIRY);
    assert_eq!(offer.replay_safe_until, EXPIRY + 900);
}

#[test]
fn enforces_signed_lifetime_skew_and_arithmetic_bounds() {
    let f = Fixture::new();
    let frame = f.standard_frame();
    assert!(f.open(&frame, CLOCK - 300).is_ok());
    assert_eq!(f.open(&frame, CLOCK - 301).err(), Some(Error::Time));
    assert!(f.open(&frame, EXPIRY + 299).is_ok());
    assert_eq!(f.open(&frame, EXPIRY + 300).err(), Some(Error::Time));
    assert_eq!(f.open(&frame, u64::MAX).err(), Some(Error::Time));
    for expiry in [EXPIRY - 1, EXPIRY + 1] {
        let frame = f.frame(body(expiry, &f.routes), CLOCK);
        assert_eq!(f.open(&frame, CLOCK).err(), Some(Error::Time));
    }
    let frame = f.frame(body(u64::MAX, &f.routes), u64::MAX - 1);
    assert_eq!(f.open(&frame, u64::MAX - 301).err(), Some(Error::Time));

    let expiry = u64::MAX - 500;
    let created_at = expiry - 86_400;
    let frame = f.frame(body(expiry, &f.routes), created_at);
    assert_eq!(f.open(&frame, created_at).err(), Some(Error::Time));
}

#[test]
fn rejects_untrusted_or_noncanonical_routes() {
    let f = Fixture::new();
    let frame = f.standard_frame();
    let other = vec!["wss://other.example/".to_owned()];
    for local_relays in [&[][..], &other, &[ROUTE.to_owned(), ROUTE.to_owned()]] {
        assert_eq!(
            open_offer(&f.local, &frame, 65_536, None, local_relays, CLOCK).err(),
            Some(Error::Route)
        );
    }
    for relay in [
        "https://peer.example/",
        "wss://PEER.example/",
        "wss://peer.example",
        "wss://name@peer.example/",
        "wss://name:password@peer.example/",
        "wss://peer.example/?q=x",
        "wss://peer.example/#part",
        "wss:/// ",
    ] {
        let routes = vec![relay.to_owned()];
        let frame = f.frame(body(EXPIRY, &routes), CLOCK);
        assert_eq!(f.open(&frame, CLOCK).err(), Some(Error::Route));
    }
    let overlong = format!("{ROUTE}{}", "x".repeat(512 - ROUTE.len() + 1));
    let too_many = (0..17)
        .map(|index| format!("wss://peer.example/{index:02}"))
        .collect();
    for routes in [
        vec![],
        vec![ROUTE.to_owned(), ROUTE.to_owned()],
        vec!["wss://z.example/".to_owned(), ROUTE.to_owned()],
        vec![overlong],
        too_many,
    ] {
        let frame = f.frame(body(EXPIRY, &routes), CLOCK);
        assert_eq!(f.open(&frame, CLOCK).err(), Some(Error::Route));
    }
    let routes: Vec<_> = (0..16)
        .map(|index| {
            let prefix = format!("ws://peer.example/{index:02}/");
            format!("{prefix}{}", "x".repeat(512 - prefix.len()))
        })
        .collect();
    let frame = f.frame(body(EXPIRY, &routes), CLOCK);
    assert!(open_offer(&f.local, &frame, 65_536, None, &routes, CLOCK).is_ok());
}

#[test]
fn rejects_wrong_recipient_inviter_and_unauthenticated_carriers() {
    let f = Fixture::new();
    let frame = f.standard_frame();
    assert_eq!(
        open_offer(&f.author, &frame, 65_536, None, &f.routes, CLOCK).err(),
        Some(Error::Outer)
    );
    assert_eq!(
        open_offer(
            &f.local,
            &frame,
            65_536,
            Some(f.carrier.public_key()),
            &f.routes,
            CLOCK
        )
        .err(),
        Some(Error::Seal)
    );

    let carrier: Value = serde_json::from_slice(&frame).unwrap();
    for (field, replacement) in [
        ("id", Value::String("0".repeat(64))),
        ("sig", Value::String("0".repeat(128))),
        ("unknown", Value::Bool(true)),
    ] {
        let mut tampered = carrier.clone();
        tampered[field] = replacement;
        assert_eq!(f.open(&bytes(&tampered), CLOCK).err(), Some(Error::Outer));
    }
    let duplicate = format!(
        r#"{{"kind":7435,{}"#,
        &std::str::from_utf8(&frame).unwrap()[1..]
    );
    assert_eq!(
        f.open(duplicate.as_bytes(), CLOCK).err(),
        Some(Error::Outer)
    );
    assert_eq!(f.open(b"{", CLOCK).err(), Some(Error::Outer));
}

#[test]
fn rejects_wrong_carrier_kind_tag_shape_and_ciphertext() {
    let f = Fixture::new();
    let frame = f.standard_frame();
    let event: Event = serde_json::from_slice(&frame).unwrap();
    let mut reversed = f.carrier_tags();
    reversed.reverse();
    let mut extra = f.carrier_tags();
    extra.push(f.recipient_tag());
    for tags in [reversed, extra, Vec::new()] {
        let carrier = signed(&f.carrier, 7435, event.content.clone(), tags, CARRIER_CLOCK);
        assert_eq!(f.open(&bytes(&carrier), CLOCK).err(), Some(Error::Outer));
    }
    for time in ["0", "021600", "21601", "+21600"] {
        let tags = [f.recipient_tag(), Tag::parse(["expiration", time]).unwrap()];
        let carrier = signed(&f.carrier, 7435, event.content.clone(), tags, CARRIER_CLOCK);
        assert_eq!(f.open(&bytes(&carrier), CLOCK).err(), Some(Error::Outer));
    }

    let wrong_kind = signed(
        &f.carrier,
        7436,
        event.content.clone(),
        f.carrier_tags(),
        CARRIER_CLOCK,
    );
    assert_eq!(f.open(&bytes(&wrong_kind), CLOCK).err(), Some(Error::Outer));
    let local_carrier = signed(
        &f.local,
        7435,
        event.content.clone(),
        f.carrier_tags(),
        CARRIER_CLOCK,
    );
    assert_eq!(
        f.open(&bytes(&local_carrier), CLOCK).err(),
        Some(Error::Outer)
    );

    let mut corrupted = event.content.into_bytes();
    corrupted[20] = if corrupted[20] == b'A' { b'B' } else { b'A' };
    let carrier = signed(
        &f.carrier,
        7435,
        String::from_utf8(corrupted).unwrap(),
        f.carrier_tags(),
        CARRIER_CLOCK,
    );
    assert_eq!(f.open(&bytes(&carrier), CLOCK).err(), Some(Error::Seal));
}

#[test]
fn rejects_invalid_seal_kind_shape_signer_and_signature() {
    let f = Fixture::new();
    let rumor = bytes(&f.rumor(body(EXPIRY, &f.routes), CLOCK));
    let seal = f.seal(&f.author, &rumor);
    let wrong_kind = signed(&f.author, 14, seal.content.clone(), [], SEAL_CLOCK);
    let tagged = signed(
        &f.author,
        13,
        seal.content.clone(),
        [f.recipient_tag()],
        SEAL_CLOCK,
    );
    let local_signer = signed(&f.local, 13, seal.content.clone(), [], SEAL_CLOCK);
    let carrier_signer = f.seal(&f.carrier, &rumor);
    for invalid_seal in [wrong_kind, tagged, local_signer, carrier_signer] {
        let carrier = f.wrap_seal(&f.carrier, &bytes(&invalid_seal));
        assert_eq!(f.open(&bytes(&carrier), CLOCK).err(), Some(Error::Seal));
    }
    let mut invalid_signature = serde_json::to_value(&seal).unwrap();
    invalid_signature["sig"] = Value::String("0".repeat(128));
    let carrier = f.wrap_seal(&f.carrier, &bytes(&invalid_signature));
    assert_eq!(f.open(&bytes(&carrier), CLOCK).err(), Some(Error::Seal));
}

#[test]
fn rejects_unauthenticated_rumor_coordinates() {
    let f = Fixture::new();
    let rumor = f.rumor(body(EXPIRY, &f.routes), CLOCK);
    let mut wrong_author = rumor.clone();
    wrong_author.pubkey = f.carrier.public_key();
    wrong_author.id = Some(wrong_author.compute_id());
    let mut wrong_kind = rumor.clone();
    wrong_kind.kind = Kind::from(24864);
    wrong_kind.id = Some(wrong_kind.compute_id());
    let mut wrong_tag = rumor.clone();
    wrong_tag.tags = Tags::from_list(vec![
        Tag::parse(["p", &f.carrier.public_key().to_hex()]).unwrap(),
    ]);
    wrong_tag.id = Some(wrong_tag.compute_id());
    let mut wrong_id = rumor.clone();
    wrong_id.content.push(' ');
    for invalid_rumor in [wrong_author, wrong_kind, wrong_tag, wrong_id] {
        let carrier = f.wrap_rumor(&f.carrier, &invalid_rumor);
        assert_eq!(f.open(&bytes(&carrier), CLOCK).err(), Some(Error::Rumor));
    }
    let mut signed_rumor_shape = serde_json::to_value(&rumor).unwrap();
    signed_rumor_shape["sig"] = Value::String("0".repeat(128));
    let seal = f.seal(&f.author, &bytes(&signed_rumor_shape));
    let carrier = f.wrap_seal(&f.carrier, &bytes(&seal));
    assert_eq!(f.open(&bytes(&carrier), CLOCK).err(), Some(Error::Rumor));

    let invalid_ciphertext = signed(&f.author, 13, "AAAA".to_owned(), [], SEAL_CLOCK);
    let carrier = f.wrap_seal(&f.carrier, &bytes(&invalid_ciphertext));
    assert_eq!(f.open(&bytes(&carrier), CLOCK).err(), Some(Error::Rumor));
}

#[test]
fn refuses_other_versions_and_noncanonical_offer_json() {
    let f = Fixture::new();
    let canonical = body(EXPIRY, &f.routes);
    let reordered = format!(
        r#"{{"expires_at":{EXPIRY},"v":2,{}"#,
        canonical.splitn(3, ',').nth(2).unwrap()
    );
    for invalid in [
        canonical.replacen(r#""v":2"#, r#""v":1"#, 1),
        canonical.replacen(r#""v":2"#, r#""v":"2""#, 1),
        canonical.replacen(r#""v":2"#, r#""v":2.0"#, 1),
        canonical.replacen(r#""v":2"#, r#""v":2,"v":2"#, 1),
        canonical.replacen(r#""v":2"#, r#""v":2,"other":true"#, 1),
        canonical.replacen(r#""v":2"#, r#""v": 2"#, 1),
        canonical.replacen(ROOM_HEX, &"AB".repeat(16), 1),
        canonical.replacen(GROUP_HEX, &"23".repeat(31), 1),
        reordered,
        "{".to_owned(),
    ] {
        let frame = f.frame(invalid, CLOCK);
        assert_eq!(f.open(&frame, CLOCK).err(), Some(Error::Body));
    }
}

#[test]
fn enforces_frame_and_nested_byte_caps() {
    let f = Fixture::new();
    let frame = f.standard_frame();
    assert!(open_offer(&f.local, &frame, frame.len(), None, &f.routes, CLOCK).is_ok());
    for cap in [0, frame.len() - 1, 65_537] {
        assert_eq!(
            open_offer(&f.local, &frame, cap, None, &f.routes, CLOCK).err(),
            Some(Error::Size)
        );
    }
    assert_eq!(f.open(&vec![b'x'; 65_537], CLOCK).err(), Some(Error::Size));
    let carrier = signed(
        &f.carrier,
        7435,
        "x".repeat(63 * 1024 + 1),
        f.carrier_tags(),
        CARRIER_CLOCK,
    );
    assert_eq!(f.open(&bytes(&carrier), CLOCK).err(), Some(Error::Size));

    // Raise only the outer gate by addressing the nested parser directly. NIP-44
    // padding can otherwise cause the outer cap to refuse these fixtures first.
    let oversize_seal = f.wrap_seal(&f.carrier, &vec![b'x'; 49 * 1024 + 1]);
    let oversize_seal_content = signed(&f.author, 13, "x".repeat(48 * 1024 + 1), [], SEAL_CLOCK);
    let oversize_rumor = f.seal(&f.author, &vec![b'x'; 30 * 1024 + 1]);
    let oversize_body = f.seal(
        &f.author,
        &bytes(&f.rumor("x".repeat(28 * 1024 + 1), CLOCK)),
    );
    for carrier in [
        oversize_seal,
        f.wrap_seal(&f.carrier, &bytes(&oversize_seal_content)),
        f.wrap_seal(&f.carrier, &bytes(&oversize_rumor)),
        f.wrap_seal(&f.carrier, &bytes(&oversize_body)),
    ] {
        assert_eq!(
            seal::open_signed_seal(&carrier, &f.local, None).err(),
            Some(Error::Size)
        );
    }
}

#[test]
fn enforces_tag_parser_resource_bounds() {
    let f = Fixture::new();
    let too_many_tags = (0..9).map(|_| f.recipient_tag()).collect();
    let too_many_items = Tag::parse(vec!["x"; 129]).unwrap();
    let long_item = Tag::parse(vec!["x".to_owned(), "y".repeat(513)]).unwrap();
    for tags in [too_many_tags, vec![too_many_items], vec![long_item]] {
        let carrier = signed(&f.carrier, 7435, String::new(), tags, CARRIER_CLOCK);
        assert_eq!(f.open(&bytes(&carrier), CLOCK).err(), Some(Error::Outer));
    }
}
