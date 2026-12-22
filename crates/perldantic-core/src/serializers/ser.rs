//! JSON writer: serde_json's serializer, extended to write `NaN` and `Infinity` and to take raw
//! number strings. Port of upstream `serializers/ser.rs` (itself adapted from serde_json).

use std::{io, num::FpCategory};

use serde::{Serialize, Serializer, ser::Impossible};
use serde_json::ser::{CompactFormatter, Formatter, PrettyFormatter, State};

use super::errors::PythonSerializerError;

macro_rules! tri {
    ($e:expr $(,)?) => {
        match $e {
            core::result::Result::Ok(val) => val,
            core::result::Result::Err(err) => return core::result::Result::Err(err),
        }
    };
}

type Result<T> = std::result::Result<T, PythonSerializerError>;
const TOKEN: &str = "$serde_json::private::Number";
pub struct PythonSerializer<W, F = CompactFormatter> {
    writer: W,
    formatter: F,
}

impl<W> PythonSerializer<W>
where
    W: io::Write,
{
    /// Creates a new JSON serializer.
    #[inline]
    pub fn new(writer: W) -> Self {
        PythonSerializer::with_formatter(writer, CompactFormatter)
    }
}

impl<W> PythonSerializer<W, PrettyFormatter<'_>>
where
    W: io::Write,
{
    /// Creates a new JSON pretty print serializer.
    #[inline]
    pub fn pretty(writer: W) -> Self {
        PythonSerializer::with_formatter(writer, PrettyFormatter::new())
    }
}

impl<W, F> PythonSerializer<W, F>
where
    W: io::Write,
    F: Formatter,
{
    /// Creates a new JSON visitor whose output will be written to the writer
    /// specified.
    #[inline]
    pub fn with_formatter(writer: W, formatter: F) -> Self {
        PythonSerializer { writer, formatter }
    }

    /// Unwrap the `Writer` from the `Serializer`.
    #[inline]
    pub fn into_inner(self) -> W {
        self.writer
    }
}

impl<'a, W, F> Serializer for &'a mut PythonSerializer<W, F>
where
    W: io::Write,
    F: Formatter,
{
    type Ok = ();
    type Error = PythonSerializerError;

    type SerializeSeq = Compound<'a, W, F>;
    type SerializeTuple = Compound<'a, W, F>;
    type SerializeTupleStruct = Compound<'a, W, F>;
    type SerializeTupleVariant = Compound<'a, W, F>;
    type SerializeMap = Compound<'a, W, F>;
    type SerializeStruct = Compound<'a, W, F>;
    type SerializeStructVariant = Compound<'a, W, F>;

    #[inline]
    fn serialize_bool(self, value: bool) -> Result<()> {
        self.formatter
            .write_bool(&mut self.writer, value)
            .map_err(|e| PythonSerializerError {
                message: e.to_string(),
            })
    }

    #[inline]
    fn serialize_i8(self, value: i8) -> Result<()> {
        self.formatter
            .write_i8(&mut self.writer, value)
            .map_err(|e| PythonSerializerError {
                message: e.to_string(),
            })
    }

    fn serialize_i16(self, value: i16) -> Result<Self::Ok> {
        self.formatter
            .write_i16(&mut self.writer, value)
            .map_err(|e| PythonSerializerError {
                message: e.to_string(),
            })
    }

    fn serialize_i32(self, value: i32) -> Result<Self::Ok> {
        self.formatter
            .write_i32(&mut self.writer, value)
            .map_err(|e| PythonSerializerError {
                message: e.to_string(),
            })
    }

    fn serialize_i64(self, value: i64) -> Result<Self::Ok> {
        self.formatter
            .write_i64(&mut self.writer, value)
            .map_err(|e| PythonSerializerError {
                message: e.to_string(),
            })
    }

    fn serialize_u8(self, value: u8) -> Result<Self::Ok> {
        self.formatter
            .write_u8(&mut self.writer, value)
            .map_err(|e| PythonSerializerError {
                message: e.to_string(),
            })
    }

    fn serialize_u16(self, value: u16) -> Result<Self::Ok> {
        self.formatter
            .write_u16(&mut self.writer, value)
            .map_err(|e| PythonSerializerError {
                message: e.to_string(),
            })
    }

    fn serialize_u32(self, value: u32) -> Result<Self::Ok> {
        self.formatter
            .write_u32(&mut self.writer, value)
            .map_err(|e| PythonSerializerError {
                message: e.to_string(),
            })
    }

    fn serialize_u64(self, value: u64) -> Result<Self::Ok> {
        self.formatter
            .write_u64(&mut self.writer, value)
            .map_err(|e| PythonSerializerError {
                message: e.to_string(),
            })
    }

    fn serialize_u128(self, value: u128) -> Result<()> {
        self.formatter
            .write_u128(&mut self.writer, value)
            .map_err(|e| PythonSerializerError {
                message: e.to_string(),
            })
    }

    #[inline]
    fn serialize_f32(self, value: f32) -> Result<()> {
        match value.classify() {
            FpCategory::Nan => self
                .formatter
                .write_number_str(&mut self.writer, "NaN")
                .map_err(|e| PythonSerializerError {
                    message: e.to_string(),
                }),
            FpCategory::Infinite => {
                let infinity = if value.is_sign_negative() {
                    "-Infinity"
                } else {
                    "Infinity"
                };
                self.formatter
                    .write_number_str(&mut self.writer, infinity)
                    .map_err(|e| PythonSerializerError {
                        message: e.to_string(),
                    })
            }
            _ => self
                .formatter
                .write_f32(&mut self.writer, value)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string(),
                }),
        }
    }

    fn serialize_f64(self, value: f64) -> Result<Self::Ok> {
        match value.classify() {
            FpCategory::Nan => self
                .formatter
                .write_number_str(&mut self.writer, "NaN")
                .map_err(|e| PythonSerializerError {
                    message: e.to_string(),
                }),
            FpCategory::Infinite => {
                let infinity = if value.is_sign_negative() {
                    "-Infinity"
                } else {
                    "Infinity"
                };
                self.formatter
                    .write_number_str(&mut self.writer, infinity)
                    .map_err(|e| PythonSerializerError {
                        message: e.to_string(),
                    })
            }
            _ => self
                .formatter
                .write_f64(&mut self.writer, value)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string(),
                }),
        }
    }

    fn serialize_char(self, value: char) -> Result<Self::Ok> {
        // A char encoded as UTF-8 takes 4 bytes at most.
        let mut buf = [0; 4];
        self.serialize_str(value.encode_utf8(&mut buf))
    }

    fn serialize_str(self, value: &str) -> Result<Self::Ok> {
        format_escaped_str(&mut self.writer, &mut self.formatter, value).map_err(|e| {
            PythonSerializerError {
                message: e.to_string(),
            }
        })
    }

    fn serialize_bytes(self, value: &[u8]) -> Result<()> {
        self.formatter
            .write_byte_array(&mut self.writer, value)
            .map_err(|e| PythonSerializerError {
                message: e.to_string(),
            })
    }

    fn serialize_none(self) -> Result<Self::Ok> {
        self.formatter
            .write_null(&mut self.writer)
            .map_err(|e| PythonSerializerError {
                message: e.to_string(),
            })
    }

    fn serialize_some<T>(self, value: &T) -> Result<Self::Ok>
    where
        T: ?Sized + Serialize,
    {
        value.serialize(self)
    }

    fn serialize_unit(self) -> Result<Self::Ok> {
        self.formatter
            .write_null(&mut self.writer)
            .map_err(|e| PythonSerializerError {
                message: e.to_string(),
            })
    }

    fn serialize_unit_struct(self, _name: &'static str) -> Result<Self::Ok> {
        self.serialize_unit()
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
    ) -> Result<Self::Ok> {
        self.serialize_str(variant)
    }

    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<Self::Ok> {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<Self::Ok> {
        tri!(
            self.formatter
                .begin_object(&mut self.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.formatter
                .begin_object_key(&mut self.writer, true)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(self.serialize_str(variant));
        tri!(
            self.formatter
                .end_object_key(&mut self.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.formatter
                .begin_object_value(&mut self.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(value.serialize(&mut *self));
        tri!(
            self.formatter
                .end_object_value(&mut self.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        self.formatter
            .end_object(&mut self.writer)
            .map_err(|e| PythonSerializerError {
                message: e.to_string(),
            })
    }

    fn serialize_seq(self, len: Option<usize>) -> Result<Self::SerializeSeq> {
        tri!(
            self.formatter
                .begin_array(&mut self.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        if len == Some(0) {
            tri!(
                self.formatter
                    .end_array(&mut self.writer)
                    .map_err(|e| PythonSerializerError {
                        message: e.to_string()
                    })
            );
            Ok(Compound::Map {
                ser: self,
                state: State::Empty,
            })
        } else {
            Ok(Compound::Map {
                ser: self,
                state: State::First,
            })
        }
    }

    fn serialize_tuple(self, len: usize) -> Result<Self::SerializeTuple> {
        self.serialize_seq(Some(len))
    }

    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleStruct> {
        self.serialize_seq(Some(len))
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleVariant> {
        tri!(
            self.formatter
                .begin_object(&mut self.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.formatter
                .begin_object_key(&mut self.writer, true)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(self.serialize_str(variant));
        tri!(
            self.formatter
                .end_object_key(&mut self.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.formatter
                .begin_object_value(&mut self.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        self.serialize_seq(Some(len))
    }

    fn serialize_map(self, len: Option<usize>) -> Result<Self::SerializeMap> {
        tri!(
            self.formatter
                .begin_object(&mut self.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        if len == Some(0) {
            tri!(
                self.formatter
                    .end_object(&mut self.writer)
                    .map_err(|e| PythonSerializerError {
                        message: e.to_string()
                    })
            );
            Ok(Compound::Map {
                ser: self,
                state: State::Empty,
            })
        } else {
            Ok(Compound::Map {
                ser: self,
                state: State::First,
            })
        }
    }

    fn serialize_struct(self, name: &'static str, len: usize) -> Result<Self::SerializeStruct> {
        match name {
            TOKEN => Ok(Compound::Number { ser: self }),
            _ => self.serialize_map(Some(len)),
        }
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStructVariant> {
        tri!(
            self.formatter
                .begin_object(&mut self.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.formatter
                .begin_object_key(&mut self.writer, true)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(self.serialize_str(variant));
        tri!(
            self.formatter
                .end_object_key(&mut self.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.formatter
                .begin_object_value(&mut self.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        self.serialize_map(Some(len))
    }
}

impl<W, F> serde::ser::SerializeSeq for Compound<'_, W, F>
where
    W: io::Write,
    F: Formatter,
{
    type Ok = ();
    type Error = PythonSerializerError;

    #[inline]
    fn serialize_element<T>(&mut self, value: &T) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        match self {
            Compound::Map { ser, state } => {
                tri!(
                    ser.formatter
                        .begin_array_value(&mut ser.writer, *state == State::First)
                        .map_err(|e| PythonSerializerError {
                            message: e.to_string()
                        })
                );
                *state = State::Rest;
                tri!(value.serialize(&mut **ser));
                tri!(ser.formatter.end_array_value(&mut ser.writer).map_err(|e| {
                    PythonSerializerError {
                        message: e.to_string(),
                    }
                }));
                Ok(())
            }
            Compound::Number { .. } => unreachable!(),
        }
    }

    fn end(self) -> Result<()> {
        match self {
            Compound::Map { ser, state } => {
                match state {
                    State::Empty => {}
                    _ => tri!(ser.formatter.end_array(&mut ser.writer).map_err(|e| {
                        PythonSerializerError {
                            message: e.to_string(),
                        }
                    })),
                }
                Ok(())
            }
            Compound::Number { .. } => unreachable!(),
        }
    }
}

impl<W, F> serde::ser::SerializeTuple for Compound<'_, W, F>
where
    W: io::Write,
    F: Formatter,
{
    type Ok = ();
    type Error = PythonSerializerError;

    #[inline]
    fn serialize_element<T>(&mut self, value: &T) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        serde::ser::SerializeSeq::serialize_element(self, value)
    }

    #[inline]
    fn end(self) -> Result<()> {
        serde::ser::SerializeSeq::end(self)
    }
}

impl<W, F> serde::ser::SerializeTupleStruct for Compound<'_, W, F>
where
    W: io::Write,
    F: Formatter,
{
    type Ok = ();
    type Error = PythonSerializerError;

    #[inline]
    fn serialize_field<T>(&mut self, value: &T) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        serde::ser::SerializeSeq::serialize_element(self, value)
    }

    #[inline]
    fn end(self) -> Result<()> {
        serde::ser::SerializeSeq::end(self)
    }
}

impl<W, F> serde::ser::SerializeTupleVariant for Compound<'_, W, F>
where
    W: io::Write,
    F: Formatter,
{
    type Ok = ();
    type Error = PythonSerializerError;

    #[inline]
    fn serialize_field<T>(&mut self, value: &T) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        serde::ser::SerializeSeq::serialize_element(self, value)
    }

    #[inline]
    fn end(self) -> Result<()> {
        match self {
            Compound::Map { ser, state } => {
                match state {
                    State::Empty => {}
                    _ => tri!(ser.formatter.end_array(&mut ser.writer).map_err(|e| {
                        PythonSerializerError {
                            message: e.to_string(),
                        }
                    })),
                }
                tri!(
                    ser.formatter
                        .end_object_value(&mut ser.writer)
                        .map_err(|e| PythonSerializerError {
                            message: e.to_string()
                        })
                );
                tri!(ser.formatter.end_object(&mut ser.writer).map_err(|e| {
                    PythonSerializerError {
                        message: e.to_string(),
                    }
                }));
                Ok(())
            }
            Compound::Number { .. } => unreachable!(),
        }
    }
}

impl<W, F> serde::ser::SerializeMap for Compound<'_, W, F>
where
    W: io::Write,
    F: Formatter,
{
    type Ok = ();
    type Error = PythonSerializerError;

    #[inline]
    fn serialize_key<T>(&mut self, key: &T) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        match self {
            Compound::Map { ser, state } => {
                tri!(
                    ser.formatter
                        .begin_object_key(&mut ser.writer, *state == State::First)
                        .map_err(|e| PythonSerializerError {
                            message: e.to_string()
                        })
                );
                *state = State::Rest;

                tri!(key.serialize(MapKeySerializer { ser: *ser }));

                tri!(ser.formatter.end_object_key(&mut ser.writer).map_err(|e| {
                    PythonSerializerError {
                        message: e.to_string(),
                    }
                }));
                Ok(())
            }
            Compound::Number { .. } => unreachable!(),
        }
    }

    #[inline]
    fn serialize_value<T>(&mut self, value: &T) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        match self {
            Compound::Map { ser, .. } => {
                tri!(
                    ser.formatter
                        .begin_object_value(&mut ser.writer)
                        .map_err(|e| PythonSerializerError {
                            message: e.to_string()
                        })
                );
                tri!(value.serialize(&mut **ser));
                tri!(
                    ser.formatter
                        .end_object_value(&mut ser.writer)
                        .map_err(|e| PythonSerializerError {
                            message: e.to_string()
                        })
                );
                Ok(())
            }
            Compound::Number { .. } => unreachable!(),
        }
    }

    #[inline]
    fn end(self) -> Result<()> {
        match self {
            Compound::Map { ser, state } => {
                match state {
                    State::Empty => {}
                    _ => tri!(ser.formatter.end_object(&mut ser.writer).map_err(|e| {
                        PythonSerializerError {
                            message: e.to_string(),
                        }
                    })),
                }
                Ok(())
            }
            Compound::Number { .. } => unreachable!(),
        }
    }
}

impl<W, F> serde::ser::SerializeStruct for Compound<'_, W, F>
where
    W: io::Write,
    F: Formatter,
{
    type Ok = ();
    type Error = PythonSerializerError;

    #[inline]
    fn serialize_field<T>(&mut self, key: &'static str, value: &T) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        match self {
            Compound::Map { .. } => serde::ser::SerializeMap::serialize_entry(self, key, value),
            Compound::Number { ser, .. } => {
                if key == TOKEN {
                    tri!(value.serialize(NumberStrEmitter(ser)));
                    Ok(())
                } else {
                    Err(invalid_number())
                }
            }
        }
    }

    #[inline]
    fn end(self) -> Result<()> {
        match self {
            Compound::Map { .. } => serde::ser::SerializeMap::end(self),
            Compound::Number { .. } => Ok(()),
        }
    }
}

impl<W, F> serde::ser::SerializeStructVariant for Compound<'_, W, F>
where
    W: io::Write,
    F: Formatter,
{
    type Ok = ();
    type Error = PythonSerializerError;

    #[inline]
    fn serialize_field<T>(&mut self, key: &'static str, value: &T) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        match *self {
            Compound::Map { .. } => serde::ser::SerializeStruct::serialize_field(self, key, value),
            Compound::Number { .. } => unreachable!(),
        }
    }

    #[inline]
    fn end(self) -> Result<()> {
        match self {
            Compound::Map { ser, state } => {
                match state {
                    State::Empty => {}
                    _ => tri!(ser.formatter.end_object(&mut ser.writer).map_err(|e| {
                        PythonSerializerError {
                            message: e.to_string(),
                        }
                    })),
                }
                tri!(
                    ser.formatter
                        .end_object_value(&mut ser.writer)
                        .map_err(|e| PythonSerializerError {
                            message: e.to_string()
                        })
                );
                tri!(ser.formatter.end_object(&mut ser.writer).map_err(|e| {
                    PythonSerializerError {
                        message: e.to_string(),
                    }
                }));
                Ok(())
            }
            Compound::Number { .. } => unreachable!(),
        }
    }
}

fn format_escaped_str<W, F>(writer: &mut W, formatter: &mut F, value: &str) -> io::Result<()>
where
    W: ?Sized + io::Write,
    F: ?Sized + Formatter,
{
    tri!(formatter.begin_string(writer));
    tri!(format_escaped_str_contents(writer, formatter, value));
    formatter.end_string(writer)
}

fn format_escaped_str_contents<W, F>(
    writer: &mut W,
    formatter: &mut F,
    value: &str,
) -> io::Result<()>
where
    W: ?Sized + io::Write,
    F: ?Sized + Formatter,
{
    let bytes = value.as_bytes();

    let mut start = 0;

    for (i, &byte) in bytes.iter().enumerate() {
        let escape = ESCAPE[byte as usize];
        if escape == 0 {
            continue;
        }

        if start < i {
            tri!(formatter.write_string_fragment(writer, &value[start..i]));
        }

        let char_escape = CharEscape::from_escape_table(escape, byte);
        tri!(formatter.write_char_escape(writer, char_escape));

        start = i + 1;
    }

    if start == bytes.len() {
        return Ok(());
    }

    formatter.write_string_fragment(writer, &value[start..])
}

const BB: u8 = b'b'; // \x08
const TT: u8 = b't'; // \x09
const NN: u8 = b'n'; // \x0A
const FF: u8 = b'f'; // \x0C
const RR: u8 = b'r'; // \x0D
const QU: u8 = b'"'; // \x22
const BS: u8 = b'\\'; // \x5C
const UU: u8 = b'u'; // \x00...\x1F except the ones above
const __: u8 = 0;

// Lookup table of escape sequences. A value of b'x' at index i means that byte
// i is escaped as "\x" in JSON. A value of 0 means that byte i is not escaped.
static ESCAPE: [u8; 256] = [
    //   1   2   3   4   5   6   7   8   9   A   B   C   D   E   F
    UU, UU, UU, UU, UU, UU, UU, UU, BB, TT, NN, UU, FF, RR, UU, UU, // 0
    UU, UU, UU, UU, UU, UU, UU, UU, UU, UU, UU, UU, UU, UU, UU, UU, // 1
    __, __, QU, __, __, __, __, __, __, __, __, __, __, __, __, __, // 2
    __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, // 3
    __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, // 4
    __, __, __, __, __, __, __, __, __, __, __, __, BS, __, __, __, // 5
    __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, // 6
    __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, // 7
    __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, // 8
    __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, // 9
    __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, // A
    __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, // B
    __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, // C
    __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, // D
    __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, // E
    __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, __, // F
];

pub enum Compound<'a, W: 'a, F: 'a> {
    Map {
        ser: &'a mut PythonSerializer<W, F>,
        state: State,
    },
    Number {
        ser: &'a mut PythonSerializer<W, F>,
    },
}

/// Represents a character escape code in a type-safe manner.
pub enum CharEscape {}

impl CharEscape {
    #[inline]
    fn from_escape_table(escape: u8, byte: u8) -> serde_json::ser::CharEscape {
        match escape {
            self::BB => serde_json::ser::CharEscape::Backspace,
            self::TT => serde_json::ser::CharEscape::Tab,
            self::NN => serde_json::ser::CharEscape::LineFeed,
            self::FF => serde_json::ser::CharEscape::FormFeed,
            self::RR => serde_json::ser::CharEscape::CarriageReturn,
            self::QU => serde_json::ser::CharEscape::Quote,
            self::BS => serde_json::ser::CharEscape::ReverseSolidus,
            self::UU => serde_json::ser::CharEscape::AsciiControl(byte),
            _ => unreachable!(),
        }
    }
}

struct MapKeySerializer<'a, W: 'a, F: 'a> {
    ser: &'a mut PythonSerializer<W, F>,
}

fn key_must_be_a_string() -> PythonSerializerError {
    PythonSerializerError {
        message: "Key must be a string".to_string(),
    }
}
fn invalid_number() -> PythonSerializerError {
    PythonSerializerError {
        message: "Invalid Number".to_string(),
    }
}

impl<W, F> serde::ser::Serializer for MapKeySerializer<'_, W, F>
where
    W: io::Write,
    F: Formatter,
{
    type Ok = ();
    type Error = PythonSerializerError;

    #[inline]
    fn serialize_str(self, value: &str) -> Result<()> {
        self.ser.serialize_str(value)
    }

    #[inline]
    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
    ) -> Result<()> {
        self.ser.serialize_str(variant)
    }

    #[inline]
    fn serialize_newtype_struct<T>(self, _name: &'static str, value: &T) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        value.serialize(self)
    }

    type SerializeSeq = Impossible<(), PythonSerializerError>;
    type SerializeTuple = Impossible<(), PythonSerializerError>;
    type SerializeTupleStruct = Impossible<(), PythonSerializerError>;
    type SerializeTupleVariant = Impossible<(), PythonSerializerError>;
    type SerializeMap = Impossible<(), PythonSerializerError>;
    type SerializeStruct = Impossible<(), PythonSerializerError>;
    type SerializeStructVariant = Impossible<(), PythonSerializerError>;

    fn serialize_bool(self, _value: bool) -> Result<()> {
        Err(key_must_be_a_string())
    }

    fn serialize_i8(self, value: i8) -> Result<()> {
        tri!(
            self.ser
                .formatter
                .begin_string(&mut self.ser.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.ser
                .formatter
                .write_i8(&mut self.ser.writer, value)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.ser
                .formatter
                .end_string(&mut self.ser.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        Ok(())
    }

    fn serialize_i16(self, value: i16) -> Result<()> {
        tri!(
            self.ser
                .formatter
                .begin_string(&mut self.ser.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.ser
                .formatter
                .write_i16(&mut self.ser.writer, value)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.ser
                .formatter
                .end_string(&mut self.ser.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        Ok(())
    }

    fn serialize_i32(self, value: i32) -> Result<()> {
        tri!(
            self.ser
                .formatter
                .begin_string(&mut self.ser.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.ser
                .formatter
                .write_i32(&mut self.ser.writer, value)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.ser
                .formatter
                .end_string(&mut self.ser.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        Ok(())
    }

    fn serialize_i64(self, value: i64) -> Result<()> {
        tri!(
            self.ser
                .formatter
                .begin_string(&mut self.ser.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.ser
                .formatter
                .write_i64(&mut self.ser.writer, value)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.ser
                .formatter
                .end_string(&mut self.ser.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        Ok(())
    }

    fn serialize_i128(self, value: i128) -> Result<()> {
        tri!(
            self.ser
                .formatter
                .begin_string(&mut self.ser.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.ser
                .formatter
                .write_number_str(&mut self.ser.writer, &value.to_string())
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.ser
                .formatter
                .end_string(&mut self.ser.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        Ok(())
    }

    fn serialize_u8(self, value: u8) -> Result<()> {
        tri!(
            self.ser
                .formatter
                .begin_string(&mut self.ser.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.ser
                .formatter
                .write_u8(&mut self.ser.writer, value)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.ser
                .formatter
                .end_string(&mut self.ser.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        Ok(())
    }

    fn serialize_u16(self, value: u16) -> Result<()> {
        tri!(
            self.ser
                .formatter
                .begin_string(&mut self.ser.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.ser
                .formatter
                .write_u16(&mut self.ser.writer, value)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.ser
                .formatter
                .end_string(&mut self.ser.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        Ok(())
    }

    fn serialize_u32(self, value: u32) -> Result<()> {
        tri!(
            self.ser
                .formatter
                .begin_string(&mut self.ser.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.ser
                .formatter
                .write_u32(&mut self.ser.writer, value)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.ser
                .formatter
                .end_string(&mut self.ser.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        Ok(())
    }

    fn serialize_u64(self, value: u64) -> Result<()> {
        tri!(
            self.ser
                .formatter
                .begin_string(&mut self.ser.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.ser
                .formatter
                .write_u64(&mut self.ser.writer, value)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.ser
                .formatter
                .end_string(&mut self.ser.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        Ok(())
    }

    fn serialize_u128(self, value: u128) -> Result<()> {
        tri!(
            self.ser
                .formatter
                .begin_string(&mut self.ser.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.ser
                .formatter
                .write_number_str(&mut self.ser.writer, &value.to_string())
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        tri!(
            self.ser
                .formatter
                .end_string(&mut self.ser.writer)
                .map_err(|e| PythonSerializerError {
                    message: e.to_string()
                })
        );
        Ok(())
    }

    fn serialize_f32(self, _value: f32) -> Result<()> {
        Err(key_must_be_a_string())
    }

    fn serialize_f64(self, _value: f64) -> Result<()> {
        Err(key_must_be_a_string())
    }

    fn serialize_char(self, value: char) -> Result<()> {
        self.ser.serialize_str(&value.to_string())
    }

    fn serialize_bytes(self, _value: &[u8]) -> Result<()> {
        Err(key_must_be_a_string())
    }

    fn serialize_unit(self) -> Result<()> {
        Err(key_must_be_a_string())
    }

    fn serialize_unit_struct(self, _name: &'static str) -> Result<()> {
        Err(key_must_be_a_string())
    }

    fn serialize_newtype_variant<T>(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _value: &T,
    ) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        Err(key_must_be_a_string())
    }

    fn serialize_none(self) -> Result<()> {
        Err(key_must_be_a_string())
    }

    fn serialize_some<T>(self, _value: &T) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        Err(key_must_be_a_string())
    }

    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq> {
        Err(key_must_be_a_string())
    }

    fn serialize_tuple(self, _len: usize) -> Result<Self::SerializeTuple> {
        Err(key_must_be_a_string())
    }

    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleStruct> {
        Err(key_must_be_a_string())
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleVariant> {
        Err(key_must_be_a_string())
    }

    fn serialize_map(self, _len: Option<usize>) -> Result<Self::SerializeMap> {
        Err(key_must_be_a_string())
    }

    fn serialize_struct(self, _name: &'static str, _len: usize) -> Result<Self::SerializeStruct> {
        Err(key_must_be_a_string())
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStructVariant> {
        Err(key_must_be_a_string())
    }

    fn collect_str<T>(self, value: &T) -> Result<()>
    where
        T: ?Sized + std::fmt::Display,
    {
        self.ser.collect_str(value)
    }
}

struct NumberStrEmitter<'a, W: 'a + io::Write, F: 'a + Formatter>(&'a mut PythonSerializer<W, F>);

impl<W: io::Write, F: Formatter> serde::ser::Serializer for NumberStrEmitter<'_, W, F> {
    type Ok = ();
    type Error = PythonSerializerError;

    type SerializeSeq = Impossible<(), PythonSerializerError>;
    type SerializeTuple = Impossible<(), PythonSerializerError>;
    type SerializeTupleStruct = Impossible<(), PythonSerializerError>;
    type SerializeTupleVariant = Impossible<(), PythonSerializerError>;
    type SerializeMap = Impossible<(), PythonSerializerError>;
    type SerializeStruct = Impossible<(), PythonSerializerError>;
    type SerializeStructVariant = Impossible<(), PythonSerializerError>;

    fn serialize_bool(self, _v: bool) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_i8(self, _v: i8) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_i16(self, _v: i16) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_i32(self, _v: i32) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_i64(self, _v: i64) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_i128(self, _v: i128) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_u8(self, _v: u8) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_u16(self, _v: u16) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_u32(self, _v: u32) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_u64(self, _v: u64) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_u128(self, _v: u128) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_f32(self, _v: f32) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_f64(self, _v: f64) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_char(self, _v: char) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_str(self, value: &str) -> Result<()> {
        let NumberStrEmitter(serializer) = self;
        serializer
            .formatter
            .write_number_str(&mut serializer.writer, value)
            .map_err(|e| PythonSerializerError {
                message: e.to_string(),
            })
    }

    fn serialize_bytes(self, _value: &[u8]) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_none(self) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_some<T>(self, _value: &T) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        Err(invalid_number())
    }

    fn serialize_unit(self) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_unit_struct(self, _name: &'static str) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
    ) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_newtype_struct<T>(self, _name: &'static str, _value: &T) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        Err(invalid_number())
    }

    fn serialize_newtype_variant<T>(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _value: &T,
    ) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        Err(invalid_number())
    }

    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq> {
        Err(invalid_number())
    }

    fn serialize_tuple(self, _len: usize) -> Result<Self::SerializeTuple> {
        Err(invalid_number())
    }

    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleStruct> {
        Err(invalid_number())
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleVariant> {
        Err(invalid_number())
    }

    fn serialize_map(self, _len: Option<usize>) -> Result<Self::SerializeMap> {
        Err(invalid_number())
    }

    fn serialize_struct(self, _name: &'static str, _len: usize) -> Result<Self::SerializeStruct> {
        Err(invalid_number())
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStructVariant> {
        Err(invalid_number())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::net::Ipv4Addr;

    use serde::ser::{SerializeMap, SerializeStruct};

    use super::*;

    fn write<T: Serialize + ?Sized>(value: &T) -> Result<String> {
        let mut ser = PythonSerializer::new(Vec::new());
        value.serialize(&mut ser)?;
        Ok(String::from_utf8(ser.into_inner()).unwrap())
    }

    fn json<T: Serialize + ?Sized>(value: &T) -> String {
        write(value).unwrap()
    }

    /// A number written as its digits, the way serde_json's arbitrary-precision numbers ask for.
    struct Digits<T>(T);

    impl<T: Serialize> Serialize for Digits<T> {
        fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
            let mut number = serializer.serialize_struct(TOKEN, 1)?;
            number.serialize_field(TOKEN, &self.0)?;
            number.end()
        }
    }

    /// A number struct with a field the token does not name.
    struct NotDigits;

    impl Serialize for NotDigits {
        fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
            let mut number = serializer.serialize_struct(TOKEN, 1)?;
            number.serialize_field("value", "1")?;
            number.end()
        }
    }

    /// A map with one entry, whatever the key.
    struct Keyed<K>(K);

    impl<K: Serialize> Serialize for Keyed<K> {
        fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
            let mut map = serializer.serialize_map(Some(1))?;
            map.serialize_entry(&self.0, &0)?;
            map.end()
        }
    }

    /// Bytes, which serde otherwise writes as a sequence.
    struct Bytes(&'static [u8]);

    impl Serialize for Bytes {
        fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
            serializer.serialize_bytes(self.0)
        }
    }

    /// A key written from its Display form.
    struct Shown(u32);

    impl Serialize for Shown {
        fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
            serializer.collect_str(&format_args!("#{}", self.0))
        }
    }

    #[derive(Serialize)]
    struct Unit;

    #[derive(Serialize)]
    struct Wrapper(i8);

    #[derive(Serialize)]
    struct Pair(i16, i32);

    #[derive(Serialize)]
    struct Order {
        id: u32,
        note: Option<String>,
    }

    #[derive(Serialize)]
    enum Shape {
        Point,
        Circle(f64),
        Rect(u8, u16),
        Box { w: u32, h: u64 },
        Nothing(),
        Hollow {},
    }

    #[test]
    fn integers() {
        assert_eq!(json(&-5_i8), "-5");
        assert_eq!(json(&-300_i16), "-300");
        assert_eq!(json(&-70_000_i32), "-70000");
        assert_eq!(json(&i64::MIN), "-9223372036854775808");
        assert_eq!(json(&255_u8), "255");
        assert_eq!(json(&65_535_u16), "65535");
        assert_eq!(json(&u32::MAX), "4294967295");
        assert_eq!(json(&u64::MAX), "18446744073709551615");
        assert_eq!(json(&u128::MAX), "340282366920938463463374607431768211455");
    }

    #[test]
    fn floats_write_nan_and_infinity_as_python_does() {
        assert_eq!(json(&1.5_f32), "1.5");
        assert_eq!(json(&f32::NAN), "NaN");
        assert_eq!(json(&f32::INFINITY), "Infinity");
        assert_eq!(json(&f32::NEG_INFINITY), "-Infinity");
        assert_eq!(json(&2.25_f64), "2.25");
        assert_eq!(json(&f64::NAN), "NaN");
        assert_eq!(json(&f64::INFINITY), "Infinity");
        assert_eq!(json(&f64::NEG_INFINITY), "-Infinity");
    }

    #[test]
    fn strings_are_escaped() {
        assert_eq!(json(&'é'), "\"é\"");
        assert_eq!(json("plain"), "\"plain\"");
        assert_eq!(
            json("q\"b\\n\nt\tr\rb\u{8}f\u{c}c\u{1}end"),
            r#""q\"b\\n\nt\tr\rb\bf\fc\u0001end""#
        );
        assert_eq!(json("\n"), r#""\n""#, "an escape at the end");
    }

    #[test]
    fn bytes_none_and_unit() {
        assert_eq!(json(&Bytes(&[1, 2, 255])), "[1,2,255]");
        assert_eq!(json(&None::<i32>), "null");
        assert_eq!(json(&Some(3)), "3");
        assert_eq!(json(&()), "null");
        assert_eq!(json(&Unit), "null");
        assert_eq!(json(&Wrapper(-1)), "-1");
    }

    #[test]
    fn sequences() {
        assert_eq!(json(&Vec::<i32>::new()), "[]");
        assert_eq!(json(&vec![1, 2, 3]), "[1,2,3]");
        assert_eq!(json(&(1_u8, "a", true)), r#"[1,"a",true]"#);
        assert_eq!(json(&Pair(1, 2)), "[1,2]");
        let mut ser = PythonSerializer::new(Vec::new());
        let seq = (&mut ser).serialize_seq(None).unwrap();
        serde::ser::SerializeSeq::end(seq).unwrap();
        assert_eq!(ser.into_inner(), b"[]", "a sequence of unknown length");
    }

    #[test]
    fn enums_are_externally_tagged() {
        assert_eq!(json(&Shape::Point), r#""Point""#);
        assert_eq!(json(&Shape::Circle(1.5)), r#"{"Circle":1.5}"#);
        assert_eq!(json(&Shape::Rect(1, 2)), r#"{"Rect":[1,2]}"#);
        assert_eq!(json(&Shape::Box { w: 3, h: 4 }), r#"{"Box":{"w":3,"h":4}}"#);
        assert_eq!(json(&Shape::Nothing()), r#"{"Nothing":[]}"#);
        assert_eq!(json(&Shape::Hollow {}), r#"{"Hollow":{}}"#);
    }

    #[test]
    fn maps_and_structs() {
        assert_eq!(json(&BTreeMap::<String, i32>::new()), "{}");
        let map = BTreeMap::from([("a".to_string(), 1), ("b".to_string(), 2)]);
        assert_eq!(json(&map), r#"{"a":1,"b":2}"#);
        let order = Order { id: 7, note: None };
        assert_eq!(json(&order), r#"{"id":7,"note":null}"#);
    }

    #[test]
    fn keys_are_written_as_strings() {
        assert_eq!(json(&Keyed(-1_i8)), r#"{"-1":0}"#);
        assert_eq!(json(&Keyed(-2_i16)), r#"{"-2":0}"#);
        assert_eq!(json(&Keyed(-3_i32)), r#"{"-3":0}"#);
        assert_eq!(json(&Keyed(-4_i64)), r#"{"-4":0}"#);
        assert_eq!(json(&Keyed(i128::MIN)), format!(r#"{{"{}":0}}"#, i128::MIN));
        assert_eq!(json(&Keyed(5_u8)), r#"{"5":0}"#);
        assert_eq!(json(&Keyed(6_u16)), r#"{"6":0}"#);
        assert_eq!(json(&Keyed(7_u32)), r#"{"7":0}"#);
        assert_eq!(json(&Keyed(8_u64)), r#"{"8":0}"#);
        assert_eq!(json(&Keyed(u128::MAX)), format!(r#"{{"{}":0}}"#, u128::MAX));
        assert_eq!(json(&Keyed('k')), r#"{"k":0}"#);
        assert_eq!(json(&Keyed(Shape::Point)), r#"{"Point":0}"#);
        assert_eq!(json(&Keyed(Wrapper(9))), r#"{"9":0}"#);
        assert_eq!(json(&Keyed(Ipv4Addr::LOCALHOST)), r#"{"127.0.0.1":0}"#);
        assert_eq!(json(&Keyed(Shown(10))), r##"{"#10":0}"##);
    }

    #[test]
    fn other_keys_are_refused() {
        fn refused<K: Serialize>(key: K) {
            assert_eq!(
                write(&Keyed(key)).unwrap_err().message,
                "Key must be a string"
            );
        }
        refused(true);
        refused(1.5_f32);
        refused(1.5_f64);
        refused(Bytes(b"k"));
        refused(());
        refused(Unit);
        refused(Shape::Circle(1.0));
        refused(None::<i32>);
        refused(Some("k"));
        refused(vec![1]);
        refused((1, 2));
        refused(Pair(1, 2));
        refused(Shape::Rect(1, 2));
        refused(BTreeMap::from([(1, 2)]));
        refused(Order { id: 1, note: None });
        refused(Shape::Box { w: 1, h: 2 });
    }

    #[test]
    fn numbers_written_as_their_digits() {
        assert_eq!(json(&Digits("1.50")), "1.50");
        assert_eq!(json(&vec![Digits("1e400"), Digits("-0")]), "[1e400,-0]");
        assert_eq!(write(&NotDigits).unwrap_err().message, "Invalid Number");
    }

    #[test]
    fn number_digits_must_be_a_string() {
        fn refused<T: Serialize>(value: T) {
            assert_eq!(write(&Digits(value)).unwrap_err().message, "Invalid Number");
        }
        refused(true);
        refused(1_i8);
        refused(1_i16);
        refused(1_i32);
        refused(1_i64);
        refused(1_i128);
        refused(1_u8);
        refused(1_u16);
        refused(1_u32);
        refused(1_u64);
        refused(1_u128);
        refused(1.0_f32);
        refused(1.0_f64);
        refused('1');
        refused(Bytes(b"1"));
        refused(None::<&str>);
        refused(Some("1"));
        refused(());
        refused(Unit);
        refused(Shape::Point);
        refused(Wrapper(1));
        refused(Shape::Circle(1.0));
        refused(vec!["1"]);
        refused(("1",));
        refused(Pair(1, 2));
        refused(Shape::Rect(1, 2));
        refused(BTreeMap::from([("1", 1)]));
        refused(Order { id: 1, note: None });
        refused(Shape::Box { w: 1, h: 2 });
    }

    #[test]
    fn i128_values_are_not_supported() {
        assert!(write(&1_i128).unwrap_err().message.contains("i128"));
    }

    #[test]
    fn pretty() {
        let mut ser = PythonSerializer::pretty(Vec::new());
        BTreeMap::from([("a", vec![1, 2])])
            .serialize(&mut ser)
            .unwrap();
        assert_eq!(
            String::from_utf8(ser.into_inner()).unwrap(),
            "{\n  \"a\": [\n    1,\n    2\n  ]\n}"
        );
    }

    /// A writer that fails once it has taken `room` bytes.
    struct Full {
        room: usize,
    }

    impl io::Write for Full {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if buf.len() > self.room {
                return Err(io::Error::other("disk full"));
            }
            self.room -= buf.len();
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[derive(Serialize)]
    struct Everything {
        ints: (i8, i16, i32, i64, u8, u16, u32, u64, u128),
        floats: (f32, f32, f32, f64, f64, f64),
        text: (char, &'static str),
        empty: (Option<i32>, (), Unit, Wrapper, bool),
        shapes: Vec<Shape>,
        nothing: (Vec<i32>, BTreeMap<String, i32>),
        digits: Digits<&'static str>,
    }

    fn everything() -> Everything {
        Everything {
            ints: (1, 2, 3, 4, 5, 6, 7, 8, 9),
            floats: (
                1.5,
                f32::NAN,
                f32::NEG_INFINITY,
                2.5,
                f64::NAN,
                f64::INFINITY,
            ),
            text: ('c', "a\"b\n"),
            empty: (None, (), Unit, Wrapper(1), false),
            shapes: vec![
                Shape::Point,
                Shape::Circle(1.0),
                Shape::Rect(1, 2),
                Shape::Box { w: 1, h: 2 },
                Shape::Nothing(),
                Shape::Hollow {},
            ],
            nothing: (vec![], BTreeMap::new()),
            digits: Digits("1.0"),
        }
    }

    struct EveryKey;

    impl Serialize for EveryKey {
        fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
            let mut map = serializer.serialize_map(None)?;
            map.serialize_entry(&1_i8, &0)?;
            map.serialize_entry(&2_i16, &0)?;
            map.serialize_entry(&3_i32, &0)?;
            map.serialize_entry(&4_i64, &0)?;
            map.serialize_entry(&5_i128, &0)?;
            map.serialize_entry(&6_u8, &0)?;
            map.serialize_entry(&7_u16, &0)?;
            map.serialize_entry(&8_u32, &0)?;
            map.serialize_entry(&9_u64, &0)?;
            map.serialize_entry(&10_u128, &0)?;
            map.end()
        }
    }

    /// Every write the serializer makes can fail: whatever the writer refuses, the error is
    /// the writer's, never a panic or a half-success.
    #[test]
    fn writer_errors_come_back() {
        fn fails_everywhere<T: Serialize>(value: &T) {
            let full = json(value).len();
            for room in 0..full {
                let mut ser = PythonSerializer::new(Full { room });
                let error = value.serialize(&mut ser).unwrap_err();
                assert_eq!(error.message, "disk full", "with room for {room} bytes");
            }
            let mut ser = PythonSerializer::new(Full { room: full });
            value.serialize(&mut ser).unwrap();
        }
        fails_everywhere(&everything());
        fails_everywhere(&EveryKey);
        fails_everywhere(&Bytes(&[1, 2]));
        fails_everywhere(&Keyed('k'));
        fails_everywhere(&Keyed(Shape::Point));
        fails_everywhere(&Keyed(Ipv4Addr::LOCALHOST));
    }
}
