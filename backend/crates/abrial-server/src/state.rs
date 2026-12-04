use abrial_core::{load_ddl, AbrialError, AbrialResult, Network, NucleoConfig};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Canonical calendar scheduling preset directly from `ddl.htm:715-737`.
pub const PRESET_CALENDAR_DDL: &str = r#"
Work:CLASS(Beg\Beg,Len\Len,End\End)
Beg:LINK(Beg:&Work,B_of:[INT])
End:LINK(End:&Work,End-of:[INT])
Len:LINK(Len:&Work,Len-of:[INT])
After:LINK(Before:{&Work},After:{&Work})

Rule0:RULE(Beg(W,B)=>GT(B,0))
Rule0l:RULE(Len(W,L)=>GT(L,0))
Rule1:RULE(Beg(W,B),Len(W,L)=>
  INT(E,-1),ADD(E,L),ADD(E,B),End(W,E).
Rule2:RULE(End(W,E),Len(W,L)=>
  INT(B,1),ADD(B,E),SUB(B,L),Beg(W,B).
Rule3:RULE(Beg(W,B),Len(W,L),End(W,E),INT(bx,1),ADD(bx,E),SUB(bx,L),NE(B,bx)=>
  Beg(W,bx)|
  INT(ex,-1),ADD(ex,L),ADD(ex,B),End(W,ex).
Rule4:RULE(End(W1,E),Beg(W2,B),After(W1,W2),GE(E,B)=>
  INT(x,-1),ADD(x,B),LET(E,x)|
  INT(y,1),ADD(y,E),LET(B,y).

W1:Work
W2:Work
W3:Work
Beg(W1, 1)
Len(W1, 5)
Beg(W2, 6)
Len(W2, 3)
Beg(W3, 9)
Len(W3, 2)
After(W1, W2)
After(W2, W3)
"#;

/// Canonical bidirectional virtual association preset from `vr.htm:513-671`.
pub const PRESET_FAMILY_DDL: &str = r#"
Личность:CLASS()
ПолКласс:CLASS()
Муж:ПолКласс
Жен:ПолКласс
Иван:Личность
Пётр:Личность
Анна:Личность
Ольга:Личность
Папа:Личность

Родитель:LINK(Ребёнок:{&Личность}, Родитель:{&Личность})
Пол:LINK(Кто:&Личность, Значение:{&ПолКласс})
Брат:LINK(Брат(X):{&Личность}, Брат_для(Y):{&Личность})

Родитель(Иван, Папа)
Родитель(Пётр, Папа)
Родитель(Анна, Папа)
Пол(Иван, Муж)
Пол(Пётр, Муж)
Пол(Анна, Жен)
Пол(Ольга, Жен)

Брат(X, Y) :- Родитель(X, Z), Родитель(Y, Z), Пол(Y, Муж:ПолКласс), NE(X, Y).
"#;

/// Transient event & invariant rollback preset (banking transfer with non-negative balance invariant).
pub const PRESET_BANKING_DDL: &str = r#"
Account:CLASS()
Balance:LINK(Acc:&Account, Amount:[INT])
RuleNonNeg:RULE(Balance(A, V) => GE(V, 0))
RuleTransfer:RULE(Transfer(From, To, Amt), Balance(From, Bf), Balance(To, Bt) =>
  INT(nf, 0), ADD(nf, Bf), SUB(nf, Amt), LET(Bf, nf),
  INT(nt, 0), ADD(nt, Bt), ADD(nt, Amt), LET(Bt, nt))

Alice:Account
Bob:Account
Charlie:Account
Balance(Alice, 100)
Balance(Bob, 50)
Balance(Charlie, 25)
"#;

/// One named semantic knowledge base hosted by `abrial-server`.
#[derive(Debug)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub description: String,
    pub preset: String,
    pub network: Network,
}

/// Thread-safe registry of Abrial workspaces.
#[derive(Debug, Default)]
pub struct WorkspaceManager {
    pub workspaces: BTreeMap<String, Workspace>,
    next_id: u64,
    roget_path: Option<PathBuf>,
}

impl WorkspaceManager {
    pub fn new(load_demos: bool, roget_path: Option<PathBuf>) -> AbrialResult<Self> {
        let mut mgr = Self {
            workspaces: BTreeMap::new(),
            next_id: 1,
            roget_path,
        };
        if load_demos {
            mgr.create_with_id(
                "calendar",
                "Calendar Scheduling (rules.htm / ddl.htm)",
                "Active work schedule with Rule0..Rule4, cascading shifts, and backtracking on GT(B,0).",
                "calendar",
                NucleoConfig::default(),
                None,
            )?;
            mgr.create_with_id(
                "family",
                "Family Bidirectional VR (vr.htm)",
                "Bidirectional virtual association Брат(X,Y) with provenance derivation trees.",
                "family",
                NucleoConfig::default(),
                None,
            )?;
            mgr.create_with_id(
                "banking",
                "Banking Transient Events",
                "Transient Transfer(From,To,Amt) events with GE(V,0) invariant and automatic rollback.",
                "banking",
                NucleoConfig::default(),
                None,
            )?;
            if let Some(ref rp) = mgr.roget_path.clone() {
                if rp.exists() {
                    let _ = mgr.create_with_id(
                        "roget",
                        "Roget Thesaurus Schema (class1.AB)",
                        "Original 299-line class1.AB DDL: 279 classes, 16 n-ary LINKs, 270 ISA, 3 GENLK.",
                        "roget",
                        NucleoConfig::default(),
                        None,
                    );
                }
            }
        }
        Ok(mgr)
    }

    pub fn create(
        &mut self,
        name: &str,
        description: &str,
        preset: &str,
        config: NucleoConfig,
        initial_ddl: Option<&str>,
    ) -> AbrialResult<&Workspace> {
        let id = self.make_slug_id(name);
        self.create_with_id(&id, name, description, preset, config, initial_ddl)
    }

    pub fn create_with_id(
        &mut self,
        id: &str,
        name: &str,
        description: &str,
        preset: &str,
        config: NucleoConfig,
        initial_ddl: Option<&str>,
    ) -> AbrialResult<&Workspace> {
        if self.workspaces.contains_key(id) {
            return Err(AbrialError::Schema(format!(
                "workspace '{id}' already exists"
            )));
        }
        let mut net = Network::with_config(config)?;
        match preset {
            "" | "empty" => {}
            "calendar" => {
                load_ddl(&mut net, PRESET_CALENDAR_DDL, true)?;
            }
            "family" => {
                load_ddl(&mut net, PRESET_FAMILY_DDL, false)?;
            }
            "banking" => {
                load_ddl(&mut net, PRESET_BANKING_DDL, true)?;
            }
            "roget" => {
                let path = self.roget_path.as_ref().ok_or_else(|| {
                    AbrialError::Schema("class1.AB path is not configured on server".to_string())
                })?;
                let src = fs::read_to_string(path)?;
                load_ddl(&mut net, &src, false)?;
            }
            other => {
                return Err(AbrialError::Schema(format!(
                    "unknown preset '{other}' (expected empty, calendar, family, banking, or roget)"
                )));
            }
        }
        if let Some(ddl) = initial_ddl {
            if !ddl.trim().is_empty() {
                load_ddl(&mut net, ddl, true)?;
            }
        }
        self.workspaces.insert(
            id.to_string(),
            Workspace {
                id: id.to_string(),
                name: name.to_string(),
                description: description.to_string(),
                preset: if preset.is_empty() {
                    "empty".to_string()
                } else {
                    preset.to_string()
                },
                network: net,
            },
        );
        Ok(self.workspaces.get(id).unwrap())
    }

    pub fn delete(&mut self, id: &str) -> bool {
        self.workspaces.remove(id).is_some()
    }

    fn make_slug_id(&mut self, name: &str) -> String {
        let base: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect::<String>()
            .trim_matches('-')
            .to_string();
        let candidate = if base.is_empty() {
            let n = self.next_id;
            self.next_id += 1;
            format!("kb-{n}")
        } else {
            base
        };
        if !self.workspaces.contains_key(&candidate) {
            return candidate;
        }
        loop {
            let n = self.next_id;
            self.next_id += 1;
            let with_num = format!("{candidate}-{n}");
            if !self.workspaces.contains_key(&with_num) {
                return with_num;
            }
        }
    }
}

/// Attempts to locate `class1.AB` relative to the current working directory or repository root.
pub fn discover_roget_path() -> Option<PathBuf> {
    let candidates = [
        Path::new("class1.AB").to_path_buf(),
        Path::new("../class1.AB").to_path_buf(),
        Path::new("../../class1.AB").to_path_buf(),
        Path::new("../../../class1.AB").to_path_buf(),
    ];
    candidates.into_iter().find(|p| p.exists())
}
