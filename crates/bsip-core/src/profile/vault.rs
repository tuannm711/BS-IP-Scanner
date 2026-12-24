//! The keys. A random data key encrypts everything; it is stored only wrapped, once with a key
//! made from the master password and once with one made from the recovery key.

use super::code::{record, Code, Damaged};
use argon2::{Algorithm, Argon2, Block, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use std::fmt;
use zeroize::{Zeroize, Zeroizing};

const KEY: usize = 32;
const NONCE: usize = 24;
/// No I, L, O and U, so that a printed key is read without doubt.
const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
pub const SHORTEST_PASSWORD: usize = 12;

/// Random bytes from the operating system. Without them nothing here is safe.
pub fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).expect("Windows gives random numbers");
    bytes
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultError {
    /// The password or the recovery key is not the right one.
    Wrong,
    /// The stored bytes were changed, or belong to something else.
    Damaged,
}

impl fmt::Display for VaultError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Wrong => "wrong password",
            Self::Damaged => "the encrypted data is damaged",
        })
    }
}

impl std::error::Error for VaultError {}

impl From<Damaged> for VaultError {
    fn from(_: Damaged) -> Self {
        Self::Damaged
    }
}

record! {
    /// How much work it is to make a key from a password.
    pub struct Cost {
        pub kib: u32,
        pub passes: u32,
    }
}

impl Cost {
    pub const NORMAL: Self = Self { kib: 64 * 1024, passes: 3 };

    /// Limits for numbers read from a file: a made-up header must not use up the memory.
    fn is_sane(&self) -> bool {
        (8..=1024 * 1024).contains(&self.kib) && (1..=20).contains(&self.passes)
    }
}

record! {
    /// The data key, encrypted with a key made from a password.
    pub struct Wrapped {
        pub cost: Cost,
        pub salt: [u8; 16],
        pub sealed: Vec8,
    }
}

record! {
    /// Stored openly. It is useless without the password or the recovery key.
    pub struct Header {
        pub version: u32,
        pub vault: [u8; 16],
        pub password: Wrapped,
        pub recovery: Wrapped,
    }
}

/// Plain bytes in a record.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Vec8(pub Vec<u8>);

impl Code for Vec8 {
    fn put(&self, out: &mut Vec<u8>) {
        super::code::put_length(self.0.len(), out);
        out.extend(&self.0);
    }
    fn take(input: &mut &[u8]) -> Result<Self, Damaged> {
        super::code::take_field(input).map(|bytes| Self(bytes.to_vec()))
    }
}

/// What a block is. Together with its id this is part of what is authenticated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Customer,
    File,
    /// An edit that was not saved when the profiles were locked.
    Draft,
    /// Only in backup files.
    Backup,
}

impl Sort {
    pub fn code(self) -> i64 {
        match self {
            Self::Customer => 1,
            Self::File => 2,
            Self::Draft => 3,
            Self::Backup => 4,
        }
    }
}

/// The recovery key as it is shown: 8 groups of 4 letters.
#[derive(Clone, PartialEq, Eq)]
pub struct RecoveryKey(Zeroizing<String>);

impl fmt::Debug for RecoveryKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RecoveryKey(…)")
    }
}

impl RecoveryKey {
    fn new() -> Self {
        let bytes = Zeroizing::new(random::<32>());
        // 5 random bits for each letter: 256 divides by 32, so every letter is as likely.
        let letter = |b: &u8| LETTERS[usize::from(b % 32)] as char;
        Self(Zeroizing::new(bytes.iter().map(letter).collect()))
    }

    /// Reads what was typed: spaces, dashes and small letters do not matter.
    pub fn read(text: &str) -> Option<Self> {
        let mut key = Zeroizing::new(String::with_capacity(32));
        for c in text.chars().filter(|c| !c.is_whitespace() && *c != '-') {
            let c = match c.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                c => c,
            };
            if key.len() == 32 || !c.is_ascii() || !LETTERS.contains(&(c as u8)) {
                return None;
            }
            key.push(c);
        }
        (key.len() == 32).then_some(Self(key))
    }

    pub fn groups(&self) -> Vec<&str> {
        (0..8).map(|i| &self.0[i * 4..i * 4 + 4]).collect()
    }

    pub fn text(&self) -> Zeroizing<String> {
        Zeroizing::new(self.groups().join("-"))
    }
}

fn derive(password: &str, salt: &[u8], cost: &Cost) -> Result<Zeroizing<[u8; KEY]>, VaultError> {
    if !cost.is_sane() {
        return Err(VaultError::Damaged);
    }
    let params = Params::new(cost.kib, cost.passes, 1, Some(KEY));
    let params = params.map_err(|_| VaultError::Damaged)?;
    let password = crate::win::composed(password);
    let mut memory = vec![Block::default(); params.block_count()];
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0; KEY]);
    let done =
        argon.hash_password_into_with_memory(password.as_bytes(), salt, &mut *key, &mut memory);
    memory.iter_mut().for_each(Zeroize::zeroize);
    done.map_err(|_| VaultError::Damaged)?;
    Ok(key)
}

fn seal(key: &[u8; KEY], place: &[u8], plain: &[u8]) -> Vec<u8> {
    let nonce: [u8; NONCE] = random();
    let payload = Payload { msg: plain, aad: place };
    let sealed = XChaCha20Poly1305::new(key.into()).encrypt(XNonce::from_slice(&nonce), payload);
    let mut out = nonce.to_vec();
    out.extend(sealed.expect("the data is much smaller than the limit"));
    out
}

fn open(key: &[u8; KEY], place: &[u8], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, VaultError> {
    if sealed.len() < NONCE {
        return Err(VaultError::Damaged);
    }
    let (nonce, msg) = sealed.split_at(NONCE);
    let payload = Payload { msg, aad: place };
    let plain = XChaCha20Poly1305::new(key.into()).decrypt(XNonce::from_slice(nonce), payload);
    plain.map(Zeroizing::new).map_err(|_| VaultError::Damaged)
}

/// What a wrapped key is bound to, so that the two cannot be exchanged.
fn wrap_place(vault: &[u8; 16], use_: &str) -> Vec<u8> {
    [b"bsip key ", use_.as_bytes(), b" ", vault].concat()
}

/// The open vault. Dropping it wipes the key.
#[derive(Clone)]
pub struct Vault {
    id: [u8; 16],
    key: Zeroizing<[u8; KEY]>,
}

impl fmt::Debug for Vault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Vault(…)")
    }
}

impl Vault {
    /// A new vault with a new data key.
    pub fn create(password: &str, cost: Cost) -> Result<(Header, Self, RecoveryKey), VaultError> {
        let vault = Self { id: random(), key: Zeroizing::new(random()) };
        let recovery = RecoveryKey::new();
        let header = Header {
            version: 1,
            vault: vault.id,
            password: vault.wrap("password", password, cost.clone())?,
            recovery: vault.wrap("recovery", &recovery.0, cost)?,
        };
        Ok((header, vault, recovery))
    }

    /// Opens with the master password.
    pub fn open(header: &Header, password: &str) -> Result<Self, VaultError> {
        Self::unwrap(header, "password", &header.password, password)
    }

    pub fn recover(header: &Header, key: &RecoveryKey) -> Result<Self, VaultError> {
        Self::unwrap(header, "recovery", &header.recovery, &key.0)
    }

    fn unwrap(
        header: &Header,
        use_: &str,
        wrapped: &Wrapped,
        password: &str,
    ) -> Result<Self, VaultError> {
        if header.version != 1 {
            return Err(VaultError::Damaged);
        }
        let key = derive(password, &wrapped.salt, &wrapped.cost)?;
        // A wrong password and a changed header look the same from here.
        let plain = open(&key, &wrap_place(&header.vault, use_), &wrapped.sealed.0);
        let plain = plain.map_err(|_| VaultError::Wrong)?;
        let mut key = Zeroizing::new([0; KEY]);
        if plain.len() != KEY {
            return Err(VaultError::Damaged);
        }
        key.copy_from_slice(&plain);
        Ok(Self { id: header.vault, key })
    }

    fn wrap(&self, use_: &str, password: &str, cost: Cost) -> Result<Wrapped, VaultError> {
        let salt: [u8; 16] = random();
        let key = derive(password, &salt, &cost)?;
        let sealed = Vec8(seal(&key, &wrap_place(&self.id, use_), &self.key[..]));
        Ok(Wrapped { cost, salt, sealed })
    }

    /// Gives the header a new master password. The old one no longer opens it.
    pub fn set_password(
        &self,
        header: &mut Header,
        password: &str,
        cost: Cost,
    ) -> Result<(), VaultError> {
        header.password = self.wrap("password", password, cost)?;
        Ok(())
    }

    /// Gives the header a new recovery key. The old one no longer opens it.
    pub fn new_recovery(&self, header: &mut Header, cost: Cost) -> Result<RecoveryKey, VaultError> {
        let recovery = RecoveryKey::new();
        header.recovery = self.wrap("recovery", &recovery.0, cost)?;
        Ok(recovery)
    }

    fn place(&self, sort: Sort, id: u64) -> Vec<u8> {
        [&b"bsip block "[..], &self.id, &sort.code().to_le_bytes(), &id.to_le_bytes()].concat()
    }

    pub fn seal(&self, sort: Sort, id: u64, plain: &[u8]) -> Vec<u8> {
        seal(&self.key, &self.place(sort, id), plain)
    }

    /// Fails when a byte was changed, or when the block belongs to another sort, id or vault.
    pub fn unseal(
        &self,
        sort: Sort,
        id: u64,
        sealed: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, VaultError> {
        open(&self.key, &self.place(sort, id), sealed)
    }
}

/// How hard a password is to guess, 0 to 4. Only a hint: it knows no word lists.
pub fn strength(password: &str) -> u8 {
    let letters: Vec<char> = password.chars().collect();
    let different = letters.iter().collect::<std::collections::BTreeSet<_>>().len();
    // Repeated letters and rows such as 12345 count little.
    let rows = letters.windows(2).filter(|w| (w[1] as i64 - w[0] as i64).abs() <= 1).count();
    let worth = letters.len().saturating_sub(rows).min(different * 2);
    match (letters.len() < SHORTEST_PASSWORD, worth) {
        (true, _) | (_, 0..=6) => u8::from(!letters.is_empty()),
        (_, 7..=11) => 2,
        (_, 12..=17) => 3,
        _ => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Little work, so that the tests are quick.
    const QUICK: Cost = Cost { kib: 8, passes: 1 };

    #[test]
    fn argon2id_gives_the_known_answer() {
        // Made with the reference program: argon2 somesalt -id -t 2 -m 16 -p 1 -l 32, "password".
        let key = derive("password", b"somesalt", &Cost { kib: 65536, passes: 2 }).unwrap();
        let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "09316115d5cf24ed5a15a31a3ba326e5cf32edc24702987c02b6566f61913cf7");
    }

    #[test]
    fn password_and_recovery_key_open_it() {
        let (header, vault, recovery) = Vault::create("đúng mật khẩu", QUICK).unwrap();
        let header = Header::from_bytes(&header.to_bytes()).unwrap();
        let sealed = vault.seal(Sort::Customer, 7, b"plain");
        for opened in [
            Vault::open(&header, "đúng mật khẩu").unwrap(),
            Vault::recover(&header, &recovery).unwrap(),
        ] {
            assert_eq!(opened.unseal(Sort::Customer, 7, &sealed).unwrap().as_slice(), b"plain");
        }
        assert_eq!(Vault::open(&header, "sai").unwrap_err(), VaultError::Wrong);
        assert_eq!(Vault::open(&header, &recovery.0).unwrap_err(), VaultError::Wrong);
        let other = RecoveryKey::new();
        assert_eq!(Vault::recover(&header, &other).unwrap_err(), VaultError::Wrong);
    }

    #[test]
    fn a_new_password_ends_the_old_one() {
        let (mut header, vault, recovery) = Vault::create("cũ", QUICK).unwrap();
        vault.set_password(&mut header, "mới", QUICK).unwrap();
        assert!(Vault::open(&header, "cũ").is_err());
        assert!(Vault::open(&header, "mới").is_ok());
        assert!(Vault::recover(&header, &recovery).is_ok(), "not changed");
        let new = vault.new_recovery(&mut header, QUICK).unwrap();
        assert!(Vault::recover(&header, &recovery).is_err());
        assert!(Vault::recover(&header, &new).is_ok());
    }

    #[test]
    fn the_same_letters_typed_in_another_way_open_it() {
        let (header, ..) = Vault::create("m\u{1EAD}t kh\u{1EA9}u", QUICK).unwrap();
        assert!(Vault::open(&header, "ma\u{0323}\u{0302}t kha\u{0302}\u{0309}u").is_ok());
        assert!(Vault::open(&header, "mat khau").is_err());
    }

    #[test]
    fn a_block_fits_only_its_place_and_only_unchanged() {
        let (header, vault, _) = Vault::create("a", QUICK).unwrap();
        let (_, stranger, _) = Vault::create("a", QUICK).unwrap();
        let sealed = vault.seal(Sort::Customer, 7, b"plain");
        assert_ne!(sealed, vault.seal(Sort::Customer, 7, b"plain"), "a new nonce each time");
        let refused = |v: &Vault, sort, id, bytes: &[u8]| v.unseal(sort, id, bytes).is_err();
        assert!(refused(&vault, Sort::Customer, 8, &sealed));
        assert!(refused(&vault, Sort::Draft, 7, &sealed));
        assert!(refused(&stranger, Sort::Customer, 7, &sealed));
        for i in 0..sealed.len() {
            let mut bad = sealed.clone();
            bad[i] ^= 1;
            assert!(refused(&vault, Sort::Customer, 7, &bad), "byte {i}");
            assert!(refused(&vault, Sort::Customer, 7, &sealed[..i]), "cut at {i}");
        }
        // The two wrapped keys cannot take each other's place.
        let swapped = Header { password: header.recovery.clone(), ..header.clone() };
        assert!(Vault::open(&swapped, "a").is_err());
    }

    #[test]
    fn a_made_up_header_does_no_harm() {
        let (header, ..) = Vault::create("a", QUICK).unwrap();
        for cost in [(u32::MAX, 1), (0, 1), (64, 0), (64, u32::MAX)] {
            let mut bad = header.clone();
            bad.password.cost = Cost { kib: cost.0, passes: cost.1 };
            assert_eq!(Vault::open(&bad, "a").unwrap_err(), VaultError::Damaged);
        }
    }

    #[test]
    fn a_recovery_key_is_read_as_people_type_it() {
        let key = RecoveryKey::new();
        let text = key.text();
        assert_eq!((text.len(), key.groups().len()), (39, 8));
        assert_eq!(RecoveryKey::read(&text).as_ref(), Some(&key));
        let typed = text.to_lowercase().replace('-', "  ").replace('0', "o").replace('1', "l");
        assert_eq!(RecoveryKey::read(&typed), Some(key));
        for bad in ["", "ABCD", &format!("{}X", *text), &text.replace(&text[..1], "U")] {
            assert_eq!(RecoveryKey::read(bad), None, "{bad}");
        }
    }

    #[test]
    fn long_and_mixed_passwords_are_stronger() {
        assert_eq!(strength(""), 0);
        assert_eq!(strength("matkhau"), 1);
        assert_eq!(strength("111111111111"), 1);
        assert_eq!(strength("123456789012"), 1);
        assert_eq!(strength("hoa mai nở sớm bên hiên nhà"), 4);
    }
}
