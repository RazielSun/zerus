//! Strict first pass over Codex records. Most are tool output, token usage
//! or control events. Validate those without building maps, strings and
//! arrays. Potential messages and session boundaries still use the ordinary
//! decoder. IgnoredAny would accept some invalid strings and huge numbers.
use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use std::fmt;

#[derive(Default, Copy, Clone)]
enum Tag {
    Event,
    Response,
    Session,
    Message,
    Item,
    #[default]
    Other,
}

#[derive(Default)]
struct Shape {
    text: Tag,
    kind: Tag,
    payload_kind: Tag,
}

pub(super) fn relevant(line: &[u8]) -> serde_json::Result<bool> {
    let shape: Shape = serde_json::from_slice(line)?;
    Ok(matches!(
        (shape.kind, shape.payload_kind),
        (Tag::Session, _) | (Tag::Event, Tag::Item) | (Tag::Response, Tag::Message)
    ))
}

#[derive(serde::Deserialize)]
#[serde(field_identifier)]
enum Field {
    #[serde(rename = "type")]
    Kind,
    #[serde(rename = "payload")]
    Payload,
    #[serde(other)]
    Other,
}

impl<'de> Deserialize<'de> for Shape {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        de.deserialize_any(ShapeVisitor)
    }
}

struct ShapeVisitor;
impl<'de> Visitor<'de> for ShapeVisitor {
    type Value = Shape;

    fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("a JSON value")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Shape, A::Error> {
        let mut shape = Shape::default();
        while let Some(field) = map.next_key::<Field>()? {
            let child = map.next_value::<Shape>()?;
            match field {
                Field::Kind => shape.kind = child.text,
                Field::Payload => shape.payload_kind = child.kind,
                Field::Other => {}
            }
        }
        Ok(shape)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Shape, A::Error> {
        while seq.next_element::<Shape>()?.is_some() {}
        Ok(Shape::default())
    }

    fn visit_str<E>(self, value: &str) -> Result<Shape, E> {
        let text = match value {
            "event_msg" => Tag::Event,
            "response_item" => Tag::Response,
            "session_meta" => Tag::Session,
            "message" => Tag::Message,
            "item_completed" | "agent_message" | "user_message" => Tag::Item,
            _ => Tag::Other,
        };
        Ok(Shape {
            text,
            ..Shape::default()
        })
    }

    fn visit_unit<E>(self) -> Result<Shape, E> {
        Ok(Shape::default())
    }
    fn visit_bool<E>(self, _: bool) -> Result<Shape, E> {
        Ok(Shape::default())
    }
    fn visit_i64<E>(self, _: i64) -> Result<Shape, E> {
        Ok(Shape::default())
    }
    fn visit_u64<E>(self, _: u64) -> Result<Shape, E> {
        Ok(Shape::default())
    }
    fn visit_f64<E>(self, _: f64) -> Result<Shape, E> {
        Ok(Shape::default())
    }
}
