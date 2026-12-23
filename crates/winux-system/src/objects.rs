//! Reads what a service tells about all its objects at once.

use zbus::{OwnedObjectPath, OwnedVariant, fdo::ManagedObjects};

pub fn has(objects: &ManagedObjects, path: &OwnedObjectPath, interface: &str) -> bool {
    objects.get(path).is_some_and(|object| object.keys().any(|name| name.as_str() == interface))
}

pub fn property<'a>(
    objects: &'a ManagedObjects,
    path: &OwnedObjectPath,
    interface: &str,
    name: &str,
) -> Option<&'a OwnedVariant> {
    let mut interfaces = objects.get(path)?.iter();
    interfaces.find(|(other, _)| other.as_str() == interface)?.1.get(name)
}

pub fn flag(objects: &ManagedObjects, path: &OwnedObjectPath, interface: &str, name: &str) -> bool {
    let value = property(objects, path, interface, name);
    value.and_then(|value| bool::try_from(value).ok()).unwrap_or(false)
}
