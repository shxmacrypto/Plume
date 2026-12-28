//! Coffre à mots de passe chiffré : clé dérivée du mot de passe maître (Argon2id),
//! contenu chiffré en AES-256-GCM. Rien n'est jamais écrit en clair sur le disque.
//! Fichier : "PLV1" | sel (16) | nonce (12) | données chiffrées (JSON).
//! `vault.bak` est la copie du coffre, chiffrée de même : elle sert quand `vault.bin` est abîmé ou absent.
use aes_gcm::{
    Aes256Gcm, KeyInit,
    aead::{Aead, AeadCore, OsRng, rand_core::RngCore},
};
use argon2::{Algorithm, Argon2, Params, Version};
use serde_json::Value;
use std::path::PathBuf;
use zeroize::Zeroize;

const MAGIC: &[u8; 4] = b"PLV1";

/// Remplit de zéros chaque texte de `v` (identifiants, mots de passe) avant qu'il soit libéré.
pub fn wipe(v: &mut Value) {
    use zeroize::Zeroize;
    match v {
        Value::String(s) => s.zeroize(),
        Value::Array(a) => a.iter_mut().for_each(wipe),
        Value::Object(o) => o.values_mut().for_each(wipe),
        _ => {}
    }
}

/// The place in `items` of a login that the interface names: `i` its place in the list it shows, `o`, `u` and `s` what it shows there.
pub fn at(items: &[Value], v: &Value) -> Option<usize> {
    let i = v["i"].as_u64()? as usize;
    let x = items.get(i)?;
    (x["o"] == v["o"] && x["u"] == v["u"] && v["s"] == crate::guard::login_scheme(x)).then_some(i)
}

/// What the open vault says of a login typed in a page.
#[derive(Debug, PartialEq)]
pub enum Typed {
    /// this very login is in it: nothing to propose
    Known,
    /// this name is in it with another password
    Update(String),
    New,
}

/// `p`: the login as a tab keeps it (`o` host, `s` scheme, `u` name, `p` password). A page that asks for the password
/// alone, once the name was given on the page before, gives no name: the only login of the site is then the one meant.
pub fn typed(items: &[Value], p: &Value) -> Typed {
    let text = |k: &str| p[k].as_str().unwrap_or("");
    let page = format!("{}://{}/", text("s"), text("o"));
    let site: Vec<&Value> = items.iter().filter(|x| crate::guard::login_fit(x, &page) == crate::guard::Fit::Exact).collect();
    match site.iter().find(|x| x["u"] == p["u"]) {
        Some(x) if x["p"] == p["p"] => return Typed::Known,
        Some(_) => return Typed::Update(text("u").into()),
        None => {}
    }
    match site[..] {
        _ if !text("u").is_empty() => Typed::New,
        _ if site.iter().any(|x| x["p"] == p["p"]) => Typed::Known,
        [one] => Typed::Update(one["u"].as_str().unwrap_or("").into()),
        _ => Typed::New,
    }
}

/// The vault opens while a tab proposes to save a login (`pend`, with its `bar`). True: save it now, the person had
/// clicked "Save" (`ask`) and only waited for the vault. Otherwise nothing is written: the bar says what the vault,
/// readable at last, has for this site, or goes if the login is there already.
pub fn settle(items: &[Value], pend: &mut Option<Value>, bar: &mut Option<Value>) -> bool {
    let (Some(p), Some(b)) = (pend.as_mut().filter(|p| bar.as_ref().is_some_and(|b| p["o"] == b["host"])), bar.as_mut()) else {
        *bar = None; // (a login is only for the host that its bar names)
        return false;
    };
    let ask = b.as_object_mut().and_then(|o| o.remove("ask")).is_some_and(|a| a == true);
    match typed(items, p) {
        Typed::Known => {
            wipe(p);
            (*pend, *bar) = (None, None);
            false
        }
        // (another name than the one the bar showed: the person has not said yes to that one)
        Typed::Update(u) if !ask || p["u"] != u.as_str() => {
            (p["u"], b["u"], b["upd"]) = (u.clone().into(), u.into(), true.into());
            false
        }
        _ => ask,
    }
}

pub struct Vault {
    path: PathBuf,
    key: Option<[u8; 32]>,
    salt: [u8; 16],
    pub items: Vec<Value>,
}

fn derive(pw: &str, salt: &[u8; 16]) -> Result<[u8; 32], String> {
    // Paramètres OWASP (19 Mio, 2 passes) : sûr, et léger en RAM
    let params = Params::new(19 * 1024, 2, 1, Some(32)).map_err(|e| e.to_string())?;
    let mut key = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params).hash_password_into(pw.as_bytes(), salt, &mut key).map_err(|e| e.to_string())?;
    Ok(key)
}

/// The two ways into a vault: the master password, or the key itself (Windows Hello).
enum Way<'a> {
    Password(&'a str),
    Key([u8; 32]),
}

impl Vault {
    pub fn new(path: PathBuf) -> Self {
        Vault { path, key: None, salt: [0; 16], items: vec![] }
    }

    pub fn exists(&self) -> bool {
        self.path.exists() || self.copy().exists()
    }

    fn copy(&self) -> PathBuf {
        crate::store::backup_of(&self.path)
    }

    /// Opens the vault file, or its copy when the file is gone or damaged; the copy then becomes the file again.
    fn enter(&mut self, way: Way) -> Result<(), String> {
        use crate::store::{Found, bytes, set_aside, write};
        let file = bytes(&self.path);
        if file == Found::Held {
            return Err("held".into()); // nothing is known of it: neither replaced nor called empty
        }
        let file = file.good();
        let copy = bytes(&self.copy()).good();
        let whole = |b: &&Vec<u8>| b.len() >= 32 && &b[..4] == MAGIC;
        let (main, spare) = (file.as_ref().filter(whole), copy.as_ref().filter(whole));
        let mut err = "corrupt".to_string();
        let mut known: Option<([u8; 16], [u8; 32])> = None;
        for (b, is_copy) in [(main, false), (spare, true)] {
            let Some(b) = b else { continue };
            let mut salt = [0u8; 16];
            salt.copy_from_slice(&b[4..20]);
            // a copy made under another master password says nothing about a file that refuses this one
            if is_copy && main.is_some_and(|m| m[4..20] != salt) {
                break;
            }
            let key = match (&way, known) {
                (Way::Key(k), _) => *k,
                (_, Some((s, k))) if s == salt => k,
                (Way::Password(pw), _) => derive(pw, &salt)?,
            };
            known = Some((salt, key));
            let Ok(mut plain) = Aes256Gcm::new(&key.into()).decrypt(b[20..32].into(), &b[32..]) else {
                err = "wrong".into();
                continue;
            };
            let items = serde_json::from_slice::<Vec<Value>>(&plain);
            plain.zeroize();
            let Ok(items) = items else {
                err = "corrupt".into();
                continue;
            };
            (self.items, self.salt, self.key) = (items, salt, Some(key));
            if !is_copy {
                if copy.as_ref() != Some(b) {
                    write(&self.copy(), b);
                }
            } else if file.is_none() || set_aside(&self.path) {
                write(&self.path, b);
            }
            return Ok(());
        }
        Err(err)
    }

    pub fn unlocked(&self) -> bool {
        self.key.is_some()
    }

    /// Crée un coffre vide (ou ré-chiffre le contenu actuel) avec un nouveau mot de passe maître.
    /// Jamais par-dessus un coffre verrouillé : son contenu n'est pas connu ici, il serait remplacé par un coffre vide.
    pub fn create(&mut self, pw: &str) -> Result<(), String> {
        if self.key.is_none() && self.exists() {
            return Err("exists".into());
        }
        if pw.chars().count() < 8 {
            return Err("short".into());
        }
        let before = (self.key, self.salt);
        OsRng.fill_bytes(&mut self.salt);
        self.key = Some(derive(pw, &self.salt)?);
        let done = self.save();
        if done.is_err() {
            (self.key, self.salt) = before; // the file kept its former password, if there was one
        }
        done
    }

    pub fn unlock(&mut self, pw: &str) -> Result<(), String> {
        self.enter(Way::Password(pw))
    }

    /// Chiffre des données annexes (notes d'onglet…) avec la clé du coffre : nonce (12) | données chiffrées.
    pub fn seal(&self, plain: &[u8]) -> Option<Vec<u8>> {
        let key = self.key?;
        let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
        let ct = Aes256Gcm::new(&key.into()).encrypt(&nonce, plain).ok()?;
        Some([nonce.as_slice(), &ct].concat())
    }

    pub fn open(&self, data: &[u8]) -> Option<Vec<u8>> {
        let key = self.key?;
        if data.len() < 13 {
            return None;
        }
        Aes256Gcm::new(&key.into()).decrypt(data[..12].into(), &data[12..]).ok()
    }

    /// Clé du coffre protégée par Windows Hello (#24), à côté du coffre.
    pub fn hello_path(&self) -> PathBuf {
        self.path.with_file_name("hello.bin")
    }

    /// Clé du coffre ouvert (activation de Windows Hello).
    pub fn key(&self) -> Option<[u8; 32]> {
        self.key
    }

    /// Déverrouillage par une clé déjà connue (Windows Hello) au lieu du mot de passe maître.
    pub fn unlock_with_key(&mut self, key: [u8; 32]) -> Result<(), String> {
        self.enter(Way::Key(key))
    }

    /// Octets aléatoires (générateur de mots de passe).
    pub fn random(n: usize) -> Vec<u8> {
        let mut b = vec![0u8; n];
        OsRng.fill_bytes(&mut b);
        b
    }

    /// Oublie la clé et les mots de passe déchiffrés (effacés de la mémoire, pas seulement libérés).
    pub fn lock(&mut self) {
        if let Some(k) = self.key.as_mut() {
            k.zeroize();
        }
        self.key = None;
        for it in &mut self.items {
            wipe(it);
        }
        self.items.clear();
    }

    pub fn save(&self) -> Result<(), String> {
        let key = self.key.ok_or("locked")?;
        let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
        let mut plain = serde_json::to_vec(&self.items).map_err(|e| e.to_string())?;
        let ct = Aes256Gcm::new(&key.into()).encrypt(&nonce, plain.as_slice()).map_err(|e| e.to_string());
        plain.zeroize();
        let ct = ct?;
        let mut out = Vec::with_capacity(32 + ct.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&self.salt);
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&ct);
        // one after the other: at any moment one of the two is whole (and a login removed is in neither)
        if !crate::store::write(&self.path, &out) {
            return Err("write".into());
        }
        crate::store::write(&self.copy(), &out);
        Ok(())
    }

    /// Ajoute ou met à jour (même site, même schéma + même identifiant). Renvoie true si quelque chose a changé.
    /// Un identifiant enregistré avant la 1.7.1 n'a pas de schéma : il compte comme https (crate::guard::login_scheme).
    pub fn upsert(&mut self, item: Value) -> bool {
        let same = |i: &Value| i["o"] == item["o"] && i["u"] == item["u"] && crate::guard::login_scheme(i) == crate::guard::login_scheme(&item);
        match self.items.iter_mut().find(|i| same(i)) {
            Some(i) if i["p"] == item["p"] => false,
            Some(i) => {
                i["p"] = item["p"].clone();
                i["t"] = item["t"].clone();
                true
            }
            None => {
                self.items.push(item);
                true
            }
        }
    }

    pub fn delete(&mut self) -> Result<(), String> {
        self.lock();
        let copy = std::fs::remove_file(self.copy());
        match std::fs::remove_file(&self.path) {
            // only the copy was left
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => copy,
            r => r,
        }
        .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lock_and_wipe_leave_no_password_text() {
        let mut v = json!({"o": "bank.example", "u": "alice", "p": "s3cret", "list": ["x", {"k": "y"}], "t": 1});
        wipe(&mut v);
        assert_eq!(v, json!({"o": "", "u": "", "p": "", "list": ["", {"k": ""}], "t": 1}));
        let mut vault = Vault::new(std::env::temp_dir().join("plume-vault-wipe-none.bin"));
        vault.items.push(json!({"p": "x"}));
        vault.lock();
        assert!(vault.items.is_empty() && !vault.unlocked());
    }

    fn login(o: &str, u: &str, p: &str) -> Value {
        json!({"o": o, "s": "https", "u": u, "p": p, "t": 1})
    }

    #[test]
    fn a_login_is_named_by_its_place_and_by_what_it_is() {
        let mut v = vec![login("a.example", "one", "1"), login("a.example", "two", "2"), json!({"o": "b.example", "p": "3"})];
        let first = json!({"i": 0, "o": "a.example", "u": "one", "s": "https"});
        assert_eq!(at(&v, &first), Some(0));
        assert_eq!(at(&v, &json!({"i": 2, "o": "b.example", "u": null, "s": "https"})), Some(2), "as push_vault names an old login");
        assert_eq!(at(&v, &json!({"i": 0, "o": "a.example", "u": "one", "s": "http"})), None);
        assert_eq!(at(&v, &json!({"i": 0})), None);
        // the same message twice, or from a list that is not up to date
        v.remove(0);
        assert_eq!(at(&v, &first), None);
        assert_eq!(at(&[], &first), None);
    }

    #[test]
    fn a_typed_login_is_compared_with_the_vault() {
        let v = [login("bank.example", "alice", "good"), login("two.example", "a", "1"), login("two.example", "b", "2")];
        let t = |o: &str, u: &str, p: &str| typed(&v, &login(o, u, p));
        assert_eq!(t("bank.example", "alice", "good"), Typed::Known);
        assert_eq!(t("bank.example", "alice", "bad"), Typed::Update("alice".into()));
        assert_eq!(t("bank.example", "bob", "good"), Typed::New);
        // the password alone (sign-in in two pages)
        assert_eq!(t("bank.example", "", "good"), Typed::Known);
        assert_eq!(t("bank.example", "", "changed"), Typed::Update("alice".into()));
        assert_eq!(t("two.example", "", "2"), Typed::Known);
        assert_eq!(t("two.example", "", "3"), Typed::New, "never a guess between two accounts");
        assert_eq!(t("new.example", "", "x"), Typed::New);
        // another host of the site, or the same one on http, is another login
        assert_eq!(t("www2.bank.example", "alice", "good"), Typed::New);
        assert_eq!(typed(&v, &json!({"o": "bank.example", "s": "http", "u": "alice", "p": "good"})), Typed::New);
    }

    /// Opening the vault for any reason must not write a login the person did not ask to save.
    #[test]
    fn only_a_click_on_save_writes_when_the_vault_opens() {
        let v = [login("bank.example", "alice", "good")];
        let bar_of = |host: &str, ask: bool| {
            let mut b = json!({"k": "save", "host": host, "u": "alice", "upd": false});
            if ask {
                b["ask"] = json!(true);
            }
            Some(b)
        };
        let bar = |ask: bool| bar_of("bank.example", ask);
        let (mut p, mut b) = (Some(login("bank.example", "alice", "bad")), bar(false));
        assert!(!settle(&v, &mut p, &mut b));
        assert_eq!(p.as_ref().unwrap()["p"], "bad", "still proposed");
        assert_eq!(b, Some(json!({"k": "save", "host": "bank.example", "u": "alice", "upd": true})), "and the bar says it is an update");
        // clicked on Save: that is what it waited for, once
        let (mut p, mut b) = (Some(login("bank.example", "alice", "bad")), bar(true));
        assert!(settle(&v, &mut p, &mut b) && p.is_some());
        assert!(!settle(&v, &mut p, &mut b), "the click counts once");
        let (mut p, mut b) = (Some(login("new.example", "bob", "x")), bar_of("new.example", true));
        assert!(settle(&v, &mut p, &mut b));
        let (mut p, mut b) = (Some(login("new.example", "bob", "x")), bar_of("new.example", false));
        assert!(!settle(&v, &mut p, &mut b) && p.is_some() && b.unwrap()["upd"] == false);
        // there already: nothing to propose
        for ask in [false, true] {
            let (mut p, mut b) = (Some(login("bank.example", "alice", "good")), bar(ask));
            assert!(!settle(&v, &mut p, &mut b) && p.is_none() && b.is_none());
        }
        // a login without a name is never written over alice's without a new click
        let (mut p, mut b) = (Some(login("bank.example", "", "changed")), bar(true));
        assert!(!settle(&v, &mut p, &mut b));
        assert_eq!((&p.unwrap()["u"], &b.as_ref().unwrap()["u"], &b.as_ref().unwrap()["upd"]), (&json!("alice"), &json!("alice"), &json!(true)));
        let (mut p, mut b) = (None, bar(true));
        assert!(!settle(&v, &mut p, &mut b) && b.is_none(), "nothing left to save");
        let (mut p, mut b) = (Some(login("other.example", "alice", "x")), bar(true));
        assert!(!settle(&v, &mut p, &mut b) && b.is_none(), "not for the host of the bar");
    }

    #[test]
    fn create_unlock_roundtrip() {
        let p = std::env::temp_dir().join(format!("plume-vault-test-{}.bin", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let mut v = Vault::new(p.clone());
        assert!(v.create("court").is_err(), "mot de passe trop court refusé");
        v.create("une phrase secrète").unwrap();
        assert!(v.upsert(json!({"o": "github.com", "u": "sam", "p": "hunter2", "t": 1})));
        assert!(!v.upsert(json!({"o": "github.com", "u": "sam", "p": "hunter2", "t": 2})), "doublon ignoré");
        assert!(v.upsert(json!({"o": "github.com", "u": "sam", "p": "nouveau", "t": 3})), "mise à jour");
        v.save().unwrap();
        let raw = std::fs::read(&p).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("nouveau"), "rien en clair sur le disque");
        v.lock();
        assert!(!v.unlocked() && v.items.is_empty());
        assert_eq!(v.unlock("mauvais mot de passe").unwrap_err(), "wrong");
        v.unlock("une phrase secrète").unwrap();
        assert_eq!(v.items.len(), 1);
        assert_eq!(v.items.iter().filter(|x| crate::guard::login_fit(x, "https://www.github.com/login") == crate::guard::Fit::Exact).count(), 1);
        assert_eq!(v.items.iter().filter(|x| crate::guard::login_fit(x, "http://github.com/login") != crate::guard::Fit::No).count(), 0);
        // the same login saved on http is another login (never mixed with the https one)
        assert!(v.upsert(json!({"o": "github.com", "s": "http", "u": "sam", "p": "autre", "t": 4})));
        assert_eq!(v.items.len(), 2);
        v.items.pop();
        assert_eq!(v.items[0]["p"], "nouveau");
        v.delete().unwrap();
        assert!(!p.exists());
    }

    /// A "create" that arrives while a vault exists on disk but is locked (a second window still showing the
    /// "Create a vault" form, a vault brought back by the hub's Moving page while Plume runs) must not replace that
    /// vault with an empty one: its passwords would be gone for good.
    #[test]
    fn create_never_overwrites_a_locked_vault() {
        let p = std::env::temp_dir().join(format!("plume-vault-overwrite-test-{}.bin", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let mut v = Vault::new(p.clone());
        v.create("first master password").unwrap();
        v.upsert(json!({"o": "bank.example", "s": "https", "u": "alice", "p": "keep-me", "t": 1}));
        v.save().unwrap();
        // the same file seen by a fresh Vault (another window's state, or after a restart): locked
        let mut other = Vault::new(p.clone());
        assert!(other.exists() && !other.unlocked());
        assert!(other.create("second master password").is_err(), "an existing locked vault is not replaced");
        assert_eq!(other.create("second master password").unwrap_err(), "exists");
        std::fs::remove_file(&p).unwrap();
        assert_eq!(other.create("second master password").unwrap_err(), "exists", "its copy counts too");
        let mut check = Vault::new(p.clone());
        check.unlock("first master password").expect("the first password still opens the vault");
        assert_eq!(check.items.len(), 1);
        assert_eq!(check.items[0]["p"], "keep-me");
        // unlocked: a new master password re-encrypts the same logins (this stays allowed)
        check.create("second master password").unwrap();
        check.lock();
        check.unlock("second master password").unwrap();
        assert_eq!(check.items[0]["p"], "keep-me");
        check.delete().unwrap();
        assert!(!check.exists());
    }

    #[test]
    fn a_damaged_vault_opens_from_its_copy() {
        let d = std::env::temp_dir().join(format!("plume-vault-copy-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("vault.bin");
        let pw = "a long master password";
        let mut v = Vault::new(p.clone());
        v.create(pw).unwrap();
        v.upsert(json!({"o": "bank.example", "s": "https", "u": "alice", "p": "keep-me", "t": 1}));
        v.save().unwrap();
        let good = std::fs::read(&p).unwrap();
        let mut one_bit = good.clone();
        *one_bit.last_mut().unwrap() ^= 1;
        for bad in [Some(vec![0u8; good.len()]), Some(vec![]), Some(one_bit.clone()), None] {
            match &bad {
                Some(b) => std::fs::write(&p, b).unwrap(),
                None => std::fs::remove_file(&p).unwrap(),
            }
            let mut v = Vault::new(p.clone());
            assert!(v.unlock("not the password").is_err() && !v.unlocked());
            v.unlock(pw).unwrap();
            assert_eq!(v.items[0]["p"], "keep-me");
            assert_eq!(std::fs::read(&p).unwrap(), good, "the copy is the vault again");
        }
        // the same with Windows Hello
        std::fs::write(&p, &one_bit).unwrap();
        let key = v.key().unwrap();
        let mut h = Vault::new(p.clone());
        h.unlock_with_key(key).unwrap();
        assert_eq!(h.items.len(), 1);
        // a vault brought from elsewhere: the copy of the former one does not answer for it
        let mut other = Vault::new(d.join("other.bin"));
        other.create("another long password").unwrap();
        std::fs::copy(d.join("other.bin"), &p).unwrap();
        assert_eq!(Vault::new(p.clone()).unlock(pw).unwrap_err(), "wrong");
        Vault::new(p.clone()).unlock("another long password").unwrap();
        std::fs::remove_dir_all(&d).unwrap();
    }
}
