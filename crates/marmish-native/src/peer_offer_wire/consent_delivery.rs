//! Offline qualification of the Peer V2 child flights.

mod fixture;

use std::ops::Range;
use std::sync::Arc;

use base64::{Engine, engine::general_purpose::STANDARD};
use cgka_engine::{DEFAULT_CIPHERSUITE, KeyPackageMetadata};
use cgka_traits::app_components::{
    NOSTR_ROUTING_COMPONENT_ID, PRIVATE_USE_APP_COMPONENT_ID_START, default_group_components,
};
use cgka_traits::engine::{KeyPackage, KeyPackageSource};
use cgka_traits::error::EngineError;
use cgka_traits::group::ProtocolProfile;
use cgka_traits::ingest::PeeledContent;
use cgka_traits::{MemberId, MessageId, TransportEndpoint};
use marmot_session::key_package_metadata;
use nostr::event::{EventId, Kind, UnsignedEvent};
use nostr::key::{Keys, PublicKey};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use transport_nostr_adapter::NostrKeyPackagePublication;
use transport_nostr_peeler::{NostrMlsPeeler, NostrTransportEvent};
use zeroize::Zeroizing;

use super::{
    CARRIER, CLOCK_SKEW, FLIGHT_TTL, FRAME_CAP, Offer, REPLAY_MARGIN, seal, valid_retention_tag,
};

const CONSENT: Kind = Kind::Custom(24866);
const DELIVERY: Kind = Kind::Custom(24867);
const ARTIFACT_CAP: usize = 20 * 1024;
const ENCODED_ARTIFACT_CAP: usize = ARTIFACT_CAP.div_ceil(3) * 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Error {
    Envelope(super::Error),
    Size,
    Body,
    Binding,
    Time,
    Package,
    PackageLifetime,
    Welcome,
    Provenance,
}

type Result<T> = std::result::Result<T, Error>;

fn envelope_error(error: super::Error) -> Error {
    match error {
        super::Error::Size => Error::Size,
        error => Error::Envelope(error),
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ConsentWire {
    v: u8,
    expires_at: u64,
    offer_id: String,
    offer_revision: String,
    package_event_id: String,
    package_ref: String,
    package_slot: String,
    package: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DeliveryWire {
    v: u8,
    expires_at: u64,
    offer_id: String,
    offer_revision: String,
    consent_revision: String,
    package_event_id: String,
    package_ref: String,
    package_slot: String,
    welcome_event_id: String,
    welcome_sha256: String,
    welcome: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PackageBinding {
    event_id: [u8; 32],
    reference: [u8; 32],
    slot: [u8; 16],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Flight {
    revision: EventId,
    created_at: u64,
    expires_at: u64,
    replay_safe_until: u64,
}

impl Flight {
    fn window(self) -> Range<u64> {
        self.created_at..self.expires_at
    }
}

struct Consent<'offer> {
    offer: &'offer Offer,
    carrier: EventId,
    flight: Flight,
    binding: PackageBinding,
    package: KeyPackage,
    package_lifetime: Range<u64>,
}

#[derive(Debug, PartialEq, Eq)]
struct Delivery {
    carrier: EventId,
    carrier_digest: [u8; 32],
    flight: Flight,
    consent_revision: EventId,
    package: PackageBinding,
    welcome_event_id: EventId,
    welcome_rumor_id: [u8; 32],
    welcome_digest: [u8; 32],
    normalized_welcome_digest: [u8; 32],
}

fn open_flight(
    frame: &[u8],
    local: &Keys,
    author: PublicKey,
    kind: Kind,
) -> Result<(EventId, UnsignedEvent)> {
    if frame.len() > FRAME_CAP {
        return Err(Error::Size);
    }
    let carrier = seal::verify_signed(frame, super::Error::Outer).map_err(envelope_error)?;
    if carrier.content.len() > seal::OUTER_CONTENT_CAP {
        return Err(Error::Size);
    }
    let recipient = local.public_key();
    let mut tags = carrier.tags.iter();
    if carrier.kind != CARRIER
        || carrier.pubkey == recipient
        || carrier.pubkey == author
        || carrier.tags.len() != 2
        || !tags
            .next()
            .is_some_and(|tag| seal::is_recipient_tag(tag, recipient))
        || !tags.next().is_some_and(valid_retention_tag)
    {
        return Err(Error::Envelope(super::Error::Outer));
    }
    let rumor = seal::open_signed_seal(&carrier, local, Some(author)).map_err(envelope_error)?;
    if rumor.kind != kind || !seal::is_exact_recipient(&rumor.tags, recipient) {
        return Err(Error::Envelope(super::Error::Rumor));
    }
    Ok((carrier.id, rumor))
}

fn body<T: DeserializeOwned + Serialize>(raw: &str) -> Result<T> {
    let value = serde_json::from_str(raw).map_err(|_| Error::Body)?;
    if serde_json::to_string(&value).map_err(|_| Error::Body)? != raw {
        return Err(Error::Body);
    }
    Ok(value)
}

fn hex<const N: usize>(value: &str, error: Error) -> Result<[u8; N]> {
    seal::fixed_hex(value, super::Error::Body).map_err(|_| error)
}

fn package_binding(id: &str, reference: &str, slot: &str) -> Result<PackageBinding> {
    Ok(PackageBinding {
        event_id: hex(id, Error::Body)?,
        reference: hex(reference, Error::Body)?,
        slot: hex(slot, Error::Body)?,
    })
}

fn bind_offer(offer: &Offer, id: &str, revision: &str) -> Result<()> {
    if hex::<16>(id, Error::Body)? != offer.offer_id
        || hex::<32>(revision, Error::Body)? != offer.revision.to_bytes()
    {
        return Err(Error::Binding);
    }
    Ok(())
}

fn artifact(encoded: &str, error: Error) -> Result<Zeroizing<Vec<u8>>> {
    if encoded.len() > ENCODED_ARTIFACT_CAP {
        return Err(Error::Size);
    }
    let raw = Zeroizing::new(STANDARD.decode(encoded).map_err(|_| error)?);
    if raw.len() > ARTIFACT_CAP {
        return Err(Error::Size);
    }
    if STANDARD.encode(raw.as_slice()) != encoded {
        return Err(error);
    }
    Ok(raw)
}

fn verify_time(created: u64, expires: u64, now: u64) -> Result<u64> {
    let latest_created = now.checked_add(CLOCK_SKEW).ok_or(Error::Time)?;
    let cutoff = expires.checked_add(CLOCK_SKEW).ok_or(Error::Time)?;
    let replay_safe_until = cutoff.checked_add(REPLAY_MARGIN).ok_or(Error::Time)?;
    if created >= expires || created > latest_created || now >= cutoff {
        return Err(Error::Time);
    }
    Ok(replay_safe_until)
}

fn parent_time(flight: Flight, parent: Range<u64>, maximum_expiration: Option<u64>) -> Result<()> {
    let lifetime_end = flight
        .created_at
        .checked_add(FLIGHT_TTL)
        .ok_or(Error::Time)?;
    if !parent.contains(&flight.created_at)
        || flight.expires_at > lifetime_end
        || maximum_expiration.is_some_and(|bound| flight.expires_at > bound)
    {
        return Err(Error::Time);
    }
    Ok(())
}

fn package_time(flight: Flight, lifetime: &Range<u64>, now: u64) -> Result<()> {
    if !lifetime.contains(&flight.created_at)
        || !lifetime.contains(&now)
        || flight.expires_at > lifetime.end
    {
        return Err(Error::PackageLifetime);
    }
    Ok(())
}

fn flight(rumor: &UnsignedEvent, expires_at: u64, now: u64) -> Result<Flight> {
    let created_at = rumor.created_at.as_secs();
    Ok(Flight {
        revision: rumor.id.ok_or(Error::Envelope(super::Error::Rumor))?,
        created_at,
        expires_at,
        replay_safe_until: verify_time(created_at, expires_at, now)?,
    })
}

fn package_publication(
    account: PublicKey,
    package: &KeyPackage,
    metadata: &KeyPackageMetadata,
    slot: [u8; 16],
    relays: &[String],
) -> NostrKeyPackagePublication {
    let wire_identifiers = |values: &[u16]| values.iter().map(|v| format!("0x{v:04x}")).collect();
    NostrKeyPackagePublication {
        client_name: None,
        account_id: MemberId::new(account.to_bytes().to_vec()),
        key_package: package.clone(),
        key_package_slot_id: ::hex::encode(slot),
        key_package_ref: metadata.key_package_ref_hex.clone(),
        mls_ciphersuite: format!("0x{:04x}", metadata.ciphersuite),
        mls_extensions: wire_identifiers(&metadata.mls_extensions),
        mls_proposals: wire_identifiers(&metadata.mls_proposals),
        app_components: metadata
            .app_components
            .iter()
            .filter(|id| **id >= PRIVATE_USE_APP_COMPONENT_ID_START)
            .map(|id| format!("0x{id:04x}"))
            .collect(),
        publish_endpoints: relays.iter().cloned().map(TransportEndpoint).collect(),
    }
}

fn verify_package(
    raw: &[u8],
    claimed: PackageBinding,
    created_at: u64,
    expected_slot: [u8; 16],
    offer: &Offer,
) -> Result<(KeyPackage, Range<u64>)> {
    let event = seal::verify_signed(raw, super::Error::Body).map_err(|_| Error::Package)?;
    let dto = NostrTransportEvent::from_nostr_event(&event).map_err(|_| Error::Package)?;
    if event.kind != Kind::Custom(30443)
        || event.pubkey != offer.recipient
        || event.created_at.as_secs() > created_at
        || serde_json::to_vec(&dto).map_err(|_| Error::Package)? != raw
    {
        return Err(Error::Package);
    }
    let Some([label, slot]) = dto.tags.first().map(Vec::as_slice) else {
        return Err(Error::Package);
    };
    if label != "d" || hex::<16>(slot, Error::Package)? != expected_slot {
        return Err(Error::Package);
    }
    let package = KeyPackage {
        bytes: artifact(&event.content, Error::Package)?.to_vec(),
        source: Some(KeyPackageSource {
            event_id: MessageId::new(event.id.to_bytes().to_vec()),
        }),
        protocol_profile: ProtocolProfile::Current,
    };
    let metadata = key_package_metadata(&package).map_err(|error| match error {
        EngineError::InvalidKeyPackageLifetime { .. } => Error::PackageLifetime,
        _ => Error::Package,
    })?;
    if metadata.protocol_profile != ProtocolProfile::Current
        || metadata.credential_identity_hex != event.pubkey.to_hex()
        || metadata.ciphersuite != u16::from(DEFAULT_CIPHERSUITE)
        || !metadata.last_resort
        || !default_group_components()
            .into_iter()
            .chain([NOSTR_ROUTING_COMPONENT_ID])
            .all(|id| metadata.app_components.contains(&id))
    {
        return Err(Error::Package);
    }
    let publication = package_publication(
        event.pubkey,
        &package,
        &metadata,
        expected_slot,
        &offer.relays,
    );
    if !publication
        .matches_prepared_event(&dto)
        .map_err(|_| Error::Package)?
    {
        return Err(Error::Package);
    }
    let verified = PackageBinding {
        event_id: event.id.to_bytes(),
        reference: hex(&metadata.key_package_ref_hex, Error::Package)?,
        slot: expected_slot,
    };
    if verified != claimed {
        return Err(Error::Binding);
    }
    Ok((package, metadata.not_before..metadata.not_after))
}

fn open_consent<'offer>(
    frame: &[u8],
    founder: &Keys,
    offer: &'offer Offer,
    expected_slot: [u8; 16],
    now: u64,
) -> Result<Consent<'offer>> {
    if founder.public_key() != offer.author {
        return Err(Error::Binding);
    }
    let (carrier, rumor) = open_flight(frame, founder, offer.recipient, CONSENT)?;
    let wire: ConsentWire = body(&rumor.content)?;
    if wire.v != 2 {
        return Err(Error::Body);
    }
    bind_offer(offer, &wire.offer_id, &wire.offer_revision)?;
    let flight = flight(&rumor, wire.expires_at, now)?;
    parent_time(flight, offer.created_at..offer.expires_at, None)?;
    let binding = package_binding(
        &wire.package_event_id,
        &wire.package_ref,
        &wire.package_slot,
    )?;
    let raw = artifact(&wire.package, Error::Package)?;
    let (package, package_lifetime) =
        verify_package(&raw, binding, flight.created_at, expected_slot, offer)?;
    package_time(flight, &package_lifetime, now)?;
    Ok(Consent {
        offer,
        carrier,
        flight,
        binding,
        package,
        package_lifetime,
    })
}

async fn open_delivery(
    frame: &[u8],
    invitee: &Arc<Keys>,
    consent: &Consent<'_>,
    now: u64,
) -> Result<Delivery> {
    let offer = consent.offer;
    if invitee.public_key() != offer.recipient {
        return Err(Error::Binding);
    }
    let (carrier, rumor) = open_flight(frame, invitee, offer.author, DELIVERY)?;
    let wire: DeliveryWire = body(&rumor.content)?;
    if wire.v != 2 {
        return Err(Error::Body);
    }
    bind_offer(offer, &wire.offer_id, &wire.offer_revision)?;
    let consent_revision = EventId::from_byte_array(hex(&wire.consent_revision, Error::Body)?);
    let package = package_binding(
        &wire.package_event_id,
        &wire.package_ref,
        &wire.package_slot,
    )?;
    if consent_revision != consent.flight.revision || package != consent.binding {
        return Err(Error::Binding);
    }
    let flight = flight(&rumor, wire.expires_at, now)?;
    parent_time(
        flight,
        consent.flight.window(),
        Some(consent.flight.expires_at),
    )?;
    package_time(flight, &consent.package_lifetime, now)?;

    let welcome = artifact(&wire.welcome, Error::Welcome)?;
    let event = seal::verify_signed(&welcome, super::Error::Body).map_err(|_| Error::Welcome)?;
    let welcome_digest = digest(&welcome);
    if event.kind != Kind::GiftWrap
        || event.content.is_empty()
        || !seal::is_exact_recipient(&event.tags, offer.recipient)
        || event.id.to_bytes() != hex::<32>(&wire.welcome_event_id, Error::Body)?
        || welcome_digest != hex::<32>(&wire.welcome_sha256, Error::Body)?
    {
        return Err(Error::Welcome);
    }
    let message = NostrTransportEvent::from_nostr_event(&event)
        .and_then(|dto| dto.to_transport_message())
        .map_err(|_| Error::Welcome)?;
    if message.id.as_slice() != event.id.to_bytes() || message.payload != *welcome {
        return Err(Error::Welcome);
    }
    let (peeled, provenance) = NostrMlsPeeler::new()
        .with_welcome_signer_arc(invitee.clone())
        .peel_welcome_with_provenance(&message)
        .await
        .map_err(|_| Error::Provenance)?;
    let PeeledContent::Welcome {
        bytes,
        key_package_event_id,
        ..
    } = peeled.content
    else {
        return Err(Error::Provenance);
    };
    if peeled.sender.as_ref().map(MemberId::as_slice) != Some(offer.author.as_bytes())
        || provenance.key_package_event_id != consent.binding.event_id
        || key_package_event_id.as_ref().map(MessageId::as_slice)
            != Some(consent.binding.event_id.as_slice())
    {
        return Err(Error::Provenance);
    }
    Ok(Delivery {
        carrier,
        carrier_digest: digest(frame),
        flight,
        consent_revision,
        package,
        welcome_event_id: event.id,
        welcome_rumor_id: provenance.rumor_event_id,
        welcome_digest,
        normalized_welcome_digest: digest(&bytes),
    })
}

fn digest(raw: &[u8]) -> [u8; 32] {
    Sha256::digest(raw).into()
}
