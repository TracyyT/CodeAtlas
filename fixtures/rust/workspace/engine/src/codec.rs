pub(crate) trait Codec {
    fn encode(&self, value: &str) -> String;

    fn name(&self) -> String {
        String::from("codec")
    }
}

pub(crate) struct Plain;

impl Codec for Plain {
    fn encode(&self, value: &str) -> String {
        value.to_owned()
    }
}

pub(crate) fn checksum(value: &str) -> usize {
    value.len()
}
