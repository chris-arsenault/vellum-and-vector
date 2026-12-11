//! An item's id: its key's serialized form as one string. A unit variant gives its
//! serialized name, text gives itself, a number its digits, and a tuple or a variant
//! holding a value joins its parts with `:` (`"soils:moor"`, `"bodies:12"`).
use serde::ser::{self, Impossible, Serialize, Serializer};
use std::fmt::{self, Display};

/// The id of `key`: its serialized form as one string.
pub fn id_of<K: Serialize + ?Sized>(key: &K) -> String {
    let mut id = Id(String::new());
    key.serialize(&mut id)
        .expect("a catalogue key serializes as variants, text, numbers and tuples of them");
    id.0
}

struct Id(String);
impl Id {
    fn part(&mut self, text: &str) {
        if !self.0.is_empty() {
            self.0.push(':');
        }
        self.0.push_str(text);
    }
}

#[derive(Debug)]
pub struct NotAnId(String);
impl Display for NotAnId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for NotAnId {}
impl ser::Error for NotAnId {
    fn custom<T: Display>(msg: T) -> Self {
        Self(msg.to_string())
    }
}
fn unsupported<T>(what: &str) -> Result<T, NotAnId> {
    Err(NotAnId(format!("a catalogue key cannot hold {what}")))
}

impl Serializer for &mut Id {
    type Ok = ();
    type Error = NotAnId;
    type SerializeSeq = Impossible<(), NotAnId>;
    type SerializeTuple = Self;
    type SerializeTupleStruct = Self;
    type SerializeTupleVariant = Self;
    type SerializeMap = Impossible<(), NotAnId>;
    type SerializeStruct = Impossible<(), NotAnId>;
    type SerializeStructVariant = Impossible<(), NotAnId>;

    fn serialize_bool(self, v: bool) -> Result<(), NotAnId> {
        self.part(if v { "true" } else { "false" });
        Ok(())
    }
    fn serialize_i8(self, v: i8) -> Result<(), NotAnId> {
        self.serialize_i64(v.into())
    }
    fn serialize_i16(self, v: i16) -> Result<(), NotAnId> {
        self.serialize_i64(v.into())
    }
    fn serialize_i32(self, v: i32) -> Result<(), NotAnId> {
        self.serialize_i64(v.into())
    }
    fn serialize_i64(self, v: i64) -> Result<(), NotAnId> {
        self.part(&v.to_string());
        Ok(())
    }
    fn serialize_u8(self, v: u8) -> Result<(), NotAnId> {
        self.serialize_u64(v.into())
    }
    fn serialize_u16(self, v: u16) -> Result<(), NotAnId> {
        self.serialize_u64(v.into())
    }
    fn serialize_u32(self, v: u32) -> Result<(), NotAnId> {
        self.serialize_u64(v.into())
    }
    fn serialize_u64(self, v: u64) -> Result<(), NotAnId> {
        self.part(&v.to_string());
        Ok(())
    }
    fn serialize_f32(self, _: f32) -> Result<(), NotAnId> {
        unsupported("a fraction")
    }
    fn serialize_f64(self, _: f64) -> Result<(), NotAnId> {
        unsupported("a fraction")
    }
    fn serialize_char(self, v: char) -> Result<(), NotAnId> {
        self.part(v.encode_utf8(&mut [0; 4]));
        Ok(())
    }
    fn serialize_str(self, v: &str) -> Result<(), NotAnId> {
        self.part(v);
        Ok(())
    }
    fn serialize_bytes(self, _: &[u8]) -> Result<(), NotAnId> {
        unsupported("bytes")
    }
    fn serialize_none(self) -> Result<(), NotAnId> {
        unsupported("an absent value")
    }
    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<(), NotAnId> {
        value.serialize(self)
    }
    fn serialize_unit(self) -> Result<(), NotAnId> {
        unsupported("nothing")
    }
    fn serialize_unit_struct(self, name: &'static str) -> Result<(), NotAnId> {
        self.part(name);
        Ok(())
    }
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
    ) -> Result<(), NotAnId> {
        self.part(variant);
        Ok(())
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        value: &T,
    ) -> Result<(), NotAnId> {
        value.serialize(self)
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<(), NotAnId> {
        self.part(variant);
        value.serialize(self)
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, NotAnId> {
        unsupported("a list")
    }
    fn serialize_tuple(self, _: usize) -> Result<Self, NotAnId> {
        Ok(self)
    }
    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<Self, NotAnId> {
        Ok(self)
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Result<Self, NotAnId> {
        self.part(variant);
        Ok(self)
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, NotAnId> {
        unsupported("a map")
    }
    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self::SerializeStruct, NotAnId> {
        unsupported("a struct")
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStructVariant, NotAnId> {
        unsupported("a struct")
    }
}
impl ser::SerializeTuple for &mut Id {
    type Ok = ();
    type Error = NotAnId;
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), NotAnId> {
        value.serialize(&mut **self)
    }
    fn end(self) -> Result<(), NotAnId> {
        Ok(())
    }
}
impl ser::SerializeTupleStruct for &mut Id {
    type Ok = ();
    type Error = NotAnId;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), NotAnId> {
        value.serialize(&mut **self)
    }
    fn end(self) -> Result<(), NotAnId> {
        Ok(())
    }
}
impl ser::SerializeTupleVariant for &mut Id {
    type Ok = ();
    type Error = NotAnId;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), NotAnId> {
        value.serialize(&mut **self)
    }
    fn end(self) -> Result<(), NotAnId> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::id_of;
    use serde::Serialize;

    #[derive(Serialize)]
    #[serde(rename_all = "kebab-case")]
    enum Kind {
        SaltGlass,
        Held(u32),
    }
    #[derive(Serialize)]
    struct Pair(&'static str, &'static str);

    #[test]
    fn an_id_is_the_keys_serialized_form_in_one_string() {
        assert_eq!(id_of(&Kind::SaltGlass), "salt-glass");
        assert_eq!(id_of(&Kind::Held(3)), "held:3");
        assert_eq!(id_of(&("soils", "moor")), "soils:moor");
        assert_eq!(id_of(&Pair("bodies", "lake")), "bodies:lake");
        assert_eq!(id_of("plain"), "plain");
    }
}
