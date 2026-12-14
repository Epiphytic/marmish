use crate::purge::{CollectionProof, Failure, ItemProof, fingerprint};
use crate::{Error, KeyRef, Label, Metadata, Namespace, Purpose, Secret};
use secret_service::{
    EncryptionType,
    blocking::{Item, SecretService},
};
use std::collections::{HashMap, HashSet};
use zbus::{
    blocking::{Connection, Proxy, fdo::DBusProxy, proxy::Builder},
    names::OwnedUniqueName,
    proxy::CacheProperties,
    zvariant::OwnedObjectPath,
};
use zeroize::Zeroizing;

pub(super) struct Provider {
    service: SecretService<'static>,
    namespace: Namespace,
}
fn bus_error(error: zbus::Error) -> Error {
    match error {
        zbus::Error::InputOutput(e) | zbus::Error::Connection(e, _)
            if e.kind() == std::io::ErrorKind::NotFound =>
        {
            Error::Unavailable
        }
        zbus::Error::InputOutput(e) | zbus::Error::Connection(e, _)
            if e.kind() == std::io::ErrorKind::PermissionDenied =>
        {
            Error::LockedOrDenied
        }
        zbus::Error::Address(_)
            if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none()
                && std::env::var_os("XDG_RUNTIME_DIR").is_none() =>
        {
            Error::Unavailable
        }
        zbus::Error::MethodError(name, _, _) => match name.as_str() {
            "org.freedesktop.DBus.Error.ServiceUnknown"
            | "org.freedesktop.DBus.Error.NameHasNoOwner" => Error::Unavailable,
            "org.freedesktop.DBus.Error.AccessDenied" | "org.freedesktop.Secret.Error.IsLocked" => {
                Error::LockedOrDenied
            }
            _ => Error::BackendFailure,
        },
        zbus::Error::FDO(e) => match *e {
            zbus::fdo::Error::ServiceUnknown(_) | zbus::fdo::Error::NameHasNoOwner(_) => {
                Error::Unavailable
            }
            zbus::fdo::Error::AccessDenied(_) => Error::LockedOrDenied,
            _ => Error::BackendFailure,
        },
        _ => Error::BackendFailure,
    }
}
fn native(error: secret_service::Error) -> Error {
    match error {
        secret_service::Error::Locked
        | secret_service::Error::Prompt
        | secret_service::Error::PromptDisconnected => Error::LockedOrDenied,
        secret_service::Error::Zbus(e) => bus_error(e),
        secret_service::Error::ZbusFdo(zbus::fdo::Error::AccessDenied(_)) => Error::LockedOrDenied,
        secret_service::Error::ZbusFdo(
            zbus::fdo::Error::ServiceUnknown(_) | zbus::fdo::Error::NameHasNoOwner(_),
        ) => Error::Unavailable,
        _ => Error::BackendFailure,
    }
}
fn attributes(reference: &KeyRef) -> HashMap<&str, &str> {
    HashMap::from([
        ("application", "marmish"),
        ("version", if reference.version() == 1 { "1" } else { "2" }),
        ("purpose", reference.purpose().as_str()),
        ("id", reference.id()),
    ])
}
fn purge_attributes_match(reference: &KeyRef, mut observed: HashMap<String, String>) -> bool {
    // GNOME may add this generic schema marker while reloading the keyring.
    if observed
        .remove("xdg:schema")
        .is_some_and(|schema| schema != "org.freedesktop.Secret.Generic")
    {
        return false;
    }
    let expected = attributes(reference);
    observed.len() == expected.len()
        && expected
            .into_iter()
            .all(|(key, value)| observed.get(key).map(String::as_str) == Some(value))
}

impl Provider {
    pub(super) fn open_default(namespace: Namespace) -> Result<Self, Error> {
        let connection = zbus::blocking::Connection::session().map_err(bus_error)?;
        let service =
            SecretService::connect_with_existing(EncryptionType::Dh, connection).map_err(native)?;
        Ok(Self { service, namespace })
    }
    pub(super) fn probe(&self) -> Result<(), Error> {
        let collection = self.service.get_default_collection().map_err(|e| match e {
            secret_service::Error::NoResult => Error::Uninitialized,
            e => native(e),
        })?;
        if collection.is_locked().map_err(native)? {
            Err(Error::LockedOrDenied)
        } else {
            Ok(())
        }
    }
    fn matches(&self, reference: &KeyRef) -> Result<Vec<Item<'_>>, Error> {
        let found = self
            .service
            .search_items(attributes(reference))
            .map_err(native)?;
        let mut items = found.unlocked;
        items.extend(found.locked);
        Ok(items)
    }
    pub(super) fn create(
        &self,
        reference: &KeyRef,
        label: &Label,
        secret: &Secret,
    ) -> Result<(), Error> {
        match self.matches(reference)?.len() {
            0 => (),
            1 => return Err(Error::Exists),
            _ => return Err(Error::Ambiguous),
        }
        self.probe()?;
        let collection = self.service.get_default_collection().map_err(native)?;
        if collection.is_locked().map_err(native)? {
            return Err(Error::LockedOrDenied);
        }
        // The wrapper can prompt on a provider relock race; callers bound this process.
        let created = collection
            .create_item(
                label.as_str(),
                attributes(reference),
                secret.as_bytes(),
                false,
                "application/octet-stream",
            )
            .map_err(native)?;
        let checked = self.load(reference).and_then(|loaded| {
            if loaded.as_bytes() == secret.as_bytes() {
                Ok(())
            } else {
                Err(Error::BackendFailure)
            }
        });
        if let Err(error) = checked {
            // Only remove the exact item this call created, never search matches.
            let _ = created.delete();
            return Err(error);
        }
        Ok(())
    }
    pub(super) fn load(&self, reference: &KeyRef) -> Result<Secret, Error> {
        let items = self.matches(reference)?;
        match items.len() {
            0 => return Err(Error::Missing),
            1 => (),
            _ => return Err(Error::Ambiguous),
        }
        if items[0].is_locked().map_err(native)? {
            return Err(Error::LockedOrDenied);
        }
        let bytes = Zeroizing::new(items[0].get_secret().map_err(native)?);
        Secret::from_slice(&bytes)
    }
    pub(super) fn list(&self) -> Result<Vec<Metadata>, Error> {
        let found = self
            .service
            .search_items(HashMap::from([
                ("application", "marmish"),
                ("version", self.namespace.version_str()),
            ]))
            .map_err(native)?;
        if found.unlocked.len() + found.locked.len() > 128 {
            return Err(Error::BackendFailure);
        }
        let mut seen = HashSet::new();
        let mut result = Vec::new();
        for item in found.unlocked.into_iter().chain(found.locked) {
            let attrs = item.get_attributes().map_err(native)?;
            let purpose = Purpose::parse(attrs.get("purpose").ok_or(Error::Malformed)?)?;
            let reference = KeyRef::new(
                self.namespace.version(),
                purpose,
                attrs.get("id").ok_or(Error::Malformed)?,
            )?;
            if !seen.insert(reference.clone()) {
                return Err(Error::Ambiguous);
            }
            result.push(Metadata {
                key_ref: reference,
                label: Label::new(&item.get_label().map_err(native)?)?,
            });
        }
        Ok(result)
    }
}

const SERVICE_NAME: &str = "org.freedesktop.secrets";
const SERVICE_PATH: &str = "/org/freedesktop/secrets";
const SERVICE_INTERFACE: &str = "org.freedesktop.Secret.Service";
const COLLECTION_INTERFACE: &str = "org.freedesktop.Secret.Collection";
const ITEM_INTERFACE: &str = "org.freedesktop.Secret.Item";

pub(super) struct PurgeProvider {
    connection: Connection,
    owner: OwnedUniqueName,
    binding: String,
}

impl PurgeProvider {
    pub(super) fn open() -> Result<Self, Failure> {
        let connection = Connection::session().map_err(bus_error)?;
        let bus = DBusProxy::new(&connection).map_err(bus_error)?;
        let owner = Self::owner(&bus)?;
        // The session bus ID and unique owner change independently of the
        // collection. Keep the owner for this operation and bind the durable
        // proof to the provider machine and the exact collections instead.
        let peer = Proxy::new(
            &connection,
            owner.clone(),
            SERVICE_PATH,
            "org.freedesktop.DBus.Peer",
        )
        .map_err(bus_error)?;
        let machine: String = peer.call("GetMachineId", &()).map_err(bus_error)?;
        let binding = fingerprint(b"marmish-secret-service-machine-v1", &[machine.as_bytes()]);
        drop(peer);
        Ok(Self {
            connection,
            owner,
            binding,
        })
    }

    fn owner(bus: &DBusProxy<'_>) -> Result<OwnedUniqueName, Error> {
        bus.get_name_owner(SERVICE_NAME.try_into().map_err(|_| Error::BackendFailure)?)
            .map_err(|error| bus_error(error.into()))
    }

    pub(super) fn binding(&self) -> Result<String, Failure> {
        Ok(self.binding.clone())
    }

    pub(super) fn verify_current(&self, expected: &str) -> Result<(), Failure> {
        let bus = DBusProxy::new(&self.connection).map_err(bus_error)?;
        if self.binding != expected || Self::owner(&bus)? != self.owner {
            return Err(Failure::ProviderChanged);
        }
        Ok(())
    }

    fn proxy(&self, path: OwnedObjectPath, interface: &'static str) -> Result<Proxy<'_>, Error> {
        // A well-known destination could silently move to another provider mid-call.
        Builder::<Proxy<'_>>::new(&self.connection)
            .destination(self.owner.clone())
            .and_then(|builder| builder.path(path))
            .and_then(|builder| builder.interface(interface))
            .and_then(|builder| builder.cache_properties(CacheProperties::No).build())
            .map_err(bus_error)
    }

    fn service(&self) -> Result<Proxy<'_>, Error> {
        self.proxy(
            OwnedObjectPath::try_from(SERVICE_PATH).map_err(|_| Error::BackendFailure)?,
            SERVICE_INTERFACE,
        )
    }

    fn collections(&self) -> Result<Vec<OwnedObjectPath>, Error> {
        let paths: Vec<OwnedObjectPath> = self
            .service()?
            .get_property("Collections")
            .map_err(bus_error)?;
        if paths.len() > 128 {
            return Err(Error::BackendFailure);
        }
        Ok(paths)
    }

    fn collection_items(collection: &Proxy<'_>) -> Result<Vec<OwnedObjectPath>, Error> {
        let items: Vec<OwnedObjectPath> = collection.get_property("Items").map_err(bus_error)?;
        if items.len() > 4096 {
            return Err(Error::BackendFailure);
        }
        Ok(items)
    }

    fn unlocked(proxy: &Proxy<'_>) -> Result<(), Error> {
        if proxy.get_property::<bool>("Locked").map_err(bus_error)? {
            return Err(Error::LockedOrDenied);
        }
        Ok(())
    }

    pub(super) fn verify_scope(&self, proof: &ItemProof) -> Result<(), Failure> {
        let expected = proof.collection.as_ref().ok_or(Error::Malformed)?;
        if expected.path.len() > 256 || expected.path == "/" {
            return Err(Error::Malformed.into());
        }
        let path =
            OwnedObjectPath::try_from(expected.path.as_str()).map_err(|_| Error::Malformed)?;
        if !self.collections()?.contains(&path) {
            return Err(Failure::ProviderChanged);
        }
        let collection = self.proxy(path, COLLECTION_INTERFACE)?;
        Self::unlocked(&collection)?;
        let created = collection
            .get_property::<u64>("Created")
            .map_err(bus_error)?;
        // GNOME Keyring can report zero for a reloaded collection. Compare
        // the timestamp when the provider supplies it on both sides.
        if created != 0 && expected.created != 0 && created != expected.created {
            return Err(Failure::ProviderChanged);
        }
        Ok(())
    }

    pub(super) fn lookup(
        &self,
        reference: &KeyRef,
    ) -> Result<Option<(ItemProof, OwnedObjectPath)>, Failure> {
        let attrs = attributes(reference);
        let (unlocked, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) = self
            .service()?
            .call("SearchItems", &(attrs,))
            .map_err(bus_error)?;
        if unlocked.len().saturating_add(locked.len()) > 1 {
            return Err(Error::Ambiguous.into());
        }
        if !locked.is_empty() {
            return Err(Error::LockedOrDenied.into());
        }
        let Some(path) = unlocked.into_iter().next() else {
            return Ok(None);
        };
        if path.as_str().len() > 256 || path.as_str() == "/" {
            return Err(Error::BackendFailure.into());
        }
        let item = self.proxy(path.clone(), ITEM_INTERFACE)?;
        Self::unlocked(&item)?;
        let observed: HashMap<String, String> =
            item.get_property("Attributes").map_err(bus_error)?;
        if !purge_attributes_match(reference, observed) {
            return Err(Failure::ItemChanged);
        }
        let mut containing = None;
        for candidate in self.collections()? {
            let collection = self.proxy(candidate.clone(), COLLECTION_INTERFACE)?;
            if !Self::collection_items(&collection)?.contains(&path) {
                continue;
            }
            if containing.is_some() {
                return Err(Error::Ambiguous.into());
            }
            Self::unlocked(&collection)?;
            let created: u64 = collection.get_property("Created").map_err(bus_error)?;
            containing = Some(CollectionProof {
                path: candidate.to_string(),
                created,
            });
        }
        let collection = containing.ok_or(Failure::ProviderChanged)?;
        if collection.path.len() > 256 || collection.path == "/" {
            return Err(Error::BackendFailure.into());
        }
        let created: u64 = item.get_property("Created").map_err(bus_error)?;
        let fingerprint = fingerprint(
            b"marmish-secret-service-item-v1",
            &[
                collection.path.as_bytes(),
                path.as_str().as_bytes(),
                &created.to_be_bytes(),
            ],
        );
        Ok(Some((
            ItemProof {
                fingerprint,
                collection: Some(collection),
            },
            path,
        )))
    }

    pub(super) fn delete(&self, path: OwnedObjectPath) -> Result<(), Error> {
        let item = self.proxy(path, ITEM_INTERFACE)?;
        // The secret-service convenience method invokes Prompt automatically.
        // Calling only Delete leaves even a prompt-required provider untouched.
        let prompt: OwnedObjectPath = item.call("Delete", &()).map_err(bus_error)?;
        if prompt.as_str() == "/" {
            Ok(())
        } else {
            Err(Error::LockedOrDenied)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn namespaces_use_disjoint_exact_attributes() {
        let legacy = KeyRef::new(1, Purpose::Nostr, &"a".repeat(64)).unwrap();
        let native = KeyRef::new(2, Purpose::Nostr, &"a".repeat(64)).unwrap();
        assert_eq!(attributes(&legacy)["version"], "1");
        assert_eq!(attributes(&native)["version"], "2");
        assert_ne!(attributes(&legacy), attributes(&native));
        assert_eq!(attributes(&native).len(), 4);
    }
    #[test]
    fn purge_accepts_only_the_generic_provider_schema_marker() {
        let key = KeyRef::new(2, Purpose::Nostr, &"a".repeat(64)).unwrap();
        let mut observed: HashMap<_, _> = attributes(&key)
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect();
        assert!(purge_attributes_match(&key, observed.clone()));
        observed.insert("xdg:schema".into(), "org.freedesktop.Secret.Generic".into());
        assert!(purge_attributes_match(&key, observed.clone()));
        observed.insert("id".into(), "b".repeat(64));
        assert!(!purge_attributes_match(&key, observed.clone()));
        observed.insert("id".into(), key.id().into());
        observed.insert("unrecognized".into(), "value".into());
        assert!(!purge_attributes_match(&key, observed.clone()));
        observed.remove("unrecognized");
        observed.insert("xdg:schema".into(), "org.example.Unrelated".into());
        assert!(!purge_attributes_match(&key, observed));
    }
    #[test]
    fn uncertain_errors_never_mean_unavailable() {
        assert_eq!(
            native(secret_service::Error::PromptDisconnected),
            Error::LockedOrDenied
        );
        assert_eq!(
            native(secret_service::Error::Unavailable),
            Error::BackendFailure
        );
        assert_eq!(native(secret_service::Error::Locked), Error::LockedOrDenied);
        assert_eq!(native(secret_service::Error::Prompt), Error::LockedOrDenied);
        assert_eq!(
            native(secret_service::Error::NoResult),
            Error::BackendFailure
        );
        assert_eq!(
            bus_error(std::io::Error::from(std::io::ErrorKind::PermissionDenied).into()),
            Error::LockedOrDenied
        );
        assert_eq!(
            bus_error(std::io::Error::from(std::io::ErrorKind::TimedOut).into()),
            Error::BackendFailure
        );
    }
}
