//! Records as bytes. A record is a number of fields, each with its length in front, so a reader
//! skips fields it does not know and gives a default to those that are missing. **Fields are only
//! ever added at the end of a record.**

use zeroize::Zeroize;

/// The bytes are not what they should be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Damaged;

pub trait Code: Sized {
    fn put(&self, out: &mut Vec<u8>);
    fn take(input: &mut &[u8]) -> Result<Self, Damaged>;

    /// Overwrites the texts. Numbers say too little to be worth it.
    fn wipe(&mut self) {}

    fn to_bytes(&self) -> Vec<u8> {
        let mut out = vec![];
        self.put(&mut out);
        out
    }

    /// Reads one value that must fill all bytes.
    fn from_bytes(mut input: &[u8]) -> Result<Self, Damaged> {
        let value = Self::take(&mut input)?;
        if input.is_empty() { Ok(value) } else { Err(Damaged) }
    }
}

fn split<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8], Damaged> {
    if n > input.len() {
        return Err(Damaged);
    }
    let (head, tail) = input.split_at(n);
    *input = tail;
    Ok(head)
}

pub(crate) fn put_length(n: usize, out: &mut Vec<u8>) {
    let n = u32::try_from(n).expect("a value of a profile is smaller than 4 GB");
    out.extend(n.to_le_bytes());
}

fn take_length(input: &mut &[u8]) -> Result<usize, Damaged> {
    let bytes = split(input, 4)?.try_into().map_err(|_| Damaged)?;
    Ok(u32::from_le_bytes(bytes) as usize)
}

/// Writes a field: its length, then its value.
pub(crate) fn put_field(value: &impl Code, out: &mut Vec<u8>) {
    let start = out.len();
    out.extend([0; 4]);
    value.put(out);
    let n = u32::try_from(out.len() - start - 4).expect("smaller than 4 GB");
    out[start..start + 4].copy_from_slice(&n.to_le_bytes());
}

pub(crate) fn take_field<'a>(input: &mut &'a [u8]) -> Result<&'a [u8], Damaged> {
    let n = take_length(input)?;
    split(input, n)
}

impl Code for i64 {
    fn put(&self, out: &mut Vec<u8>) {
        out.extend(self.to_le_bytes());
    }
    fn take(input: &mut &[u8]) -> Result<Self, Damaged> {
        split(input, 8)?.try_into().map(Self::from_le_bytes).map_err(|_| Damaged)
    }
}

impl Code for u64 {
    fn put(&self, out: &mut Vec<u8>) {
        out.extend(self.to_le_bytes());
    }
    fn take(input: &mut &[u8]) -> Result<Self, Damaged> {
        split(input, 8)?.try_into().map(Self::from_le_bytes).map_err(|_| Damaged)
    }
}

impl Code for u32 {
    fn put(&self, out: &mut Vec<u8>) {
        out.extend(self.to_le_bytes());
    }
    fn take(input: &mut &[u8]) -> Result<Self, Damaged> {
        split(input, 4)?.try_into().map(Self::from_le_bytes).map_err(|_| Damaged)
    }
}

impl Code for bool {
    fn put(&self, out: &mut Vec<u8>) {
        out.push(u8::from(*self));
    }
    fn take(input: &mut &[u8]) -> Result<Self, Damaged> {
        match split(input, 1)? {
            [0] => Ok(false),
            [1] => Ok(true),
            _ => Err(Damaged),
        }
    }
}

impl Code for String {
    fn put(&self, out: &mut Vec<u8>) {
        put_length(self.len(), out);
        out.extend(self.as_bytes());
    }
    fn take(input: &mut &[u8]) -> Result<Self, Damaged> {
        let bytes = take_field(input)?;
        std::str::from_utf8(bytes).map(str::to_string).map_err(|_| Damaged)
    }
    fn wipe(&mut self) {
        self.zeroize();
    }
}

impl<const N: usize> Code for [u8; N] {
    fn put(&self, out: &mut Vec<u8>) {
        out.extend(self);
    }
    fn take(input: &mut &[u8]) -> Result<Self, Damaged> {
        split(input, N)?.try_into().map_err(|_| Damaged)
    }
}

impl<T: Code> Code for Vec<T> {
    fn put(&self, out: &mut Vec<u8>) {
        put_length(self.len(), out);
        self.iter().for_each(|value| put_field(value, out));
    }
    fn take(input: &mut &[u8]) -> Result<Self, Damaged> {
        // The number is not trusted for reserving memory.
        (0..take_length(input)?).map(|_| T::from_bytes(take_field(input)?)).collect()
    }
    fn wipe(&mut self) {
        self.iter_mut().for_each(Code::wipe);
    }
}

impl<T: Code> Code for Option<T> {
    fn put(&self, out: &mut Vec<u8>) {
        self.is_some().put(out);
        if let Some(value) = self {
            value.put(out);
        }
    }
    fn take(input: &mut &[u8]) -> Result<Self, Damaged> {
        bool::take(input)?.then(|| T::take(input)).transpose()
    }
    fn wipe(&mut self) {
        self.iter_mut().for_each(Code::wipe);
    }
}

/// Makes a struct that is a record.
macro_rules! record {
    ($(#[$about:meta])* pub struct $name:ident {
        $($(#[$doc:meta])* pub $field:ident: $kind:ty,)*
    }) => {
        $(#[$about])*
        #[derive(Debug, Clone, Default, PartialEq, Eq)]
        pub struct $name { $($(#[$doc])* pub $field: $kind,)* }

        impl $crate::profile::code::Code for $name {
            fn put(&self, out: &mut Vec<u8>) {
                let fields: &[&str] = &[$(stringify!($field)),*];
                $crate::profile::code::put_length(fields.len(), out);
                $($crate::profile::code::put_field(&self.$field, out);)*
            }
            fn take(input: &mut &[u8]) -> Result<Self, $crate::profile::code::Damaged> {
                use $crate::profile::code::{take_field, Code as Read};
                let mut left = <u32 as Read>::take(input)?;
                let mut record = Self::default();
                $(if left > 0 {
                    record.$field = <$kind as Read>::from_bytes(take_field(input)?)?;
                    left -= 1;
                })*
                for _ in 0..left {
                    take_field(input)?;
                }
                Ok(record)
            }
            fn wipe(&mut self) {
                $($crate::profile::code::Code::wipe(&mut self.$field);)*
            }
        }
    };
}
pub(crate) use record;

#[cfg(test)]
mod tests {
    use super::*;

    record! { pub struct Old { pub a: String, pub b: i64, } }
    record! {
        pub struct New { pub a: String, pub b: i64, pub c: Vec<String>, pub d: Option<u32>, }
    }

    fn new() -> New {
        New { a: "Tủ mạng".into(), b: -5, c: vec!["x".into(), String::new()], d: Some(7) }
    }

    #[test]
    fn a_record_comes_back() {
        assert_eq!(New::from_bytes(&new().to_bytes()), Ok(new()));
        let none = vec![New::default(), new()];
        assert_eq!(Vec::<New>::from_bytes(&none.to_bytes()), Ok(none));
    }

    #[test]
    fn older_and_newer_records_are_read() {
        let old = Old { a: "Tủ mạng".into(), b: -5 };
        assert_eq!(Old::from_bytes(&new().to_bytes()), Ok(old.clone()), "more fields");
        let grown = New { a: old.a.clone(), b: old.b, ..New::default() };
        assert_eq!(New::from_bytes(&old.to_bytes()), Ok(grown), "fewer fields");
    }

    #[test]
    fn damaged_bytes_never_panic() {
        let good = vec![new(), new()].to_bytes();
        for n in 0..good.len() {
            assert_eq!(Vec::<New>::from_bytes(&good[..n]), Err(Damaged), "cut at {n}");
            for value in [0, 1, 0x7F, 0xFF] {
                let mut bad = good.clone();
                bad[n] = value;
                let _ = Vec::<New>::from_bytes(&bad);
            }
        }
        let long = [good.clone(), vec![0]].concat();
        assert_eq!(Vec::<New>::from_bytes(&long), Err(Damaged));
    }
}
