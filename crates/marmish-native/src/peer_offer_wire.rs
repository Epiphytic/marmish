//! Offline validation of the historical Peer V2 Offer wire format.

#[cfg(all(test, target_os = "linux"))]
mod consent_delivery;
mod seal;
mod tests;

use nostr::event::{EventId, Kind, Tag};
use nostr::key::{Keys, PublicKey};
use serde::{Deserialize, Serialize};
use url::Url;

use self::seal::{OUTER_CONTENT_CAP, fixed_hex, is_exact_recipient, is_recipient_tag};

const FRAME_CAP: usize = 65_536;
const CARRIER: Kind = Kind::Custom(7435);
const OFFER: Kind = Kind::Custom(24865);
const RETENTION_BUCKET: u64 = 21_600;
const FLIGHT_TTL: u64 = 86_400;
const CLOCK_SKEW: u64 = 300;
const REPLAY_MARGIN: u64 = 600;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Error {
    Size,
    Outer,
    Seal,
    Rumor,
    Body,
    Route,
    Time,
}

type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Eq, PartialEq)]
enum Version {
    V2,
}

struct Offer {
    version: Version,
    carrier_id: EventId,
    carrier_created_at: u64,
    revision: EventId,
    author: PublicKey,
    recipient: PublicKey,
    offer_id: [u8; 16],
    room_id: [u8; 16],
    transport_group_id: [u8; 32],
    relays: Vec<String>,
    created_at: u64,
    expires_at: u64,
    replay_safe_until: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct OfferWire {
    v: u8,
    expires_at: u64,
    offer_id: String,
    room_id: String,
    transport_group_id: String,
    relays: Vec<String>,
}

fn open_offer(
    local: &Keys,
    frame: &[u8],
    frame_cap: usize,
    expected_author: Option<PublicKey>,
    configured_relays: &[String],
    now: u64,
) -> Result<Offer> {
    if !(1..=FRAME_CAP).contains(&frame_cap) || frame.len() > frame_cap {
        return Err(Error::Size);
    }
    let carrier = seal::verify_signed(frame, Error::Outer)?;
    if carrier.content.len() > OUTER_CONTENT_CAP {
        return Err(Error::Size);
    }
    let recipient = local.public_key();
    let mut tags = carrier.tags.iter();
    if carrier.kind != CARRIER
        || carrier.pubkey == recipient
        || carrier.tags.len() != 2
        || !tags
            .next()
            .is_some_and(|tag| is_recipient_tag(tag, recipient))
        || !tags.next().is_some_and(valid_retention_tag)
    {
        return Err(Error::Outer);
    }
    let rumor = seal::open_signed_seal(&carrier, local, expected_author)?;
    if rumor.kind != OFFER || !is_exact_recipient(&rumor.tags, recipient) {
        return Err(Error::Rumor);
    }
    let wire: OfferWire = serde_json::from_str(&rumor.content).map_err(|_| Error::Body)?;
    if wire.v != 2 || serde_json::to_string(&wire).map_err(|_| Error::Body)? != rumor.content {
        return Err(Error::Body);
    }

    let created_at = rumor.created_at.as_secs();
    let replay_safe_until = replay_deadline(created_at, wire.expires_at, now)?;

    let offer_id = fixed_hex(&wire.offer_id, Error::Body)?;
    let room_id = fixed_hex(&wire.room_id, Error::Body)?;
    let transport_group_id = fixed_hex(&wire.transport_group_id, Error::Body)?;
    validate_relays(&wire.relays)?;
    validate_relays(configured_relays)?;
    if wire.relays != configured_relays {
        return Err(Error::Route);
    }
    Ok(Offer {
        version: Version::V2,
        carrier_id: carrier.id,
        carrier_created_at: carrier.created_at.as_secs(),
        revision: rumor.id.ok_or(Error::Rumor)?,
        author: rumor.pubkey,
        recipient,
        offer_id,
        room_id,
        transport_group_id,
        relays: wire.relays,
        created_at,
        expires_at: wire.expires_at,
        replay_safe_until,
    })
}

fn replay_deadline(created_at: u64, expires_at: u64, now: u64) -> Result<u64> {
    if expires_at != deadline(created_at, FLIGHT_TTL)?
        || created_at > deadline(now, CLOCK_SKEW)?
        || now >= deadline(expires_at, CLOCK_SKEW)?
    {
        return Err(Error::Time);
    }
    deadline(expires_at, CLOCK_SKEW + REPLAY_MARGIN)
}

fn deadline(start: u64, delta: u64) -> Result<u64> {
    start.checked_add(delta).ok_or(Error::Time)
}

fn valid_retention_tag(tag: &Tag) -> bool {
    let [name, encoded] = tag.as_slice() else {
        return false;
    };
    name == "expiration"
        && encoded.parse::<u64>().is_ok_and(|time| {
            time >= RETENTION_BUCKET
                && time.is_multiple_of(RETENTION_BUCKET)
                && time.to_string() == *encoded
        })
}

fn validate_relays(relays: &[String]) -> Result<()> {
    if !(1..=16).contains(&relays.len()) || relays.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(Error::Route);
    }
    for relay in relays {
        if relay.len() > 512 {
            return Err(Error::Route);
        }
        let url = Url::parse(relay).map_err(|_| Error::Route)?;
        if !matches!(url.scheme(), "ws" | "wss")
            || url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || url.as_str() != relay
        {
            return Err(Error::Route);
        }
    }
    Ok(())
}
