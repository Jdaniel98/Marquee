use serde::{Deserialize, Serialize};

/// An addon manifest (`/manifest.json`). Unknown fields are ignored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub id: String,
    pub version: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub logo: Option<String>,
    #[serde(default)]
    pub background: Option<String>,
    /// Content types the addon handles by default (`movie`, `series`, ...).
    #[serde(default)]
    pub types: Vec<String>,
    #[serde(default)]
    pub resources: Vec<ResourceDef>,
    #[serde(default)]
    pub catalogs: Vec<CatalogDef>,
    /// Default ID prefixes the addon answers for, such as `tt` for IMDb IDs.
    #[serde(default)]
    pub id_prefixes: Option<Vec<String>>,
    #[serde(default)]
    pub behavior_hints: ManifestBehaviorHints,
}

/// A resource entry: either a bare name (`"stream"`) or an object that
/// narrows the types and ID prefixes for that resource.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ResourceDef {
    Name(String),
    Detailed {
        name: String,
        #[serde(default)]
        types: Option<Vec<String>>,
        #[serde(default, rename = "idPrefixes")]
        id_prefixes: Option<Vec<String>>,
    },
}

impl ResourceDef {
    pub fn name(&self) -> &str {
        match self {
            ResourceDef::Name(n) => n,
            ResourceDef::Detailed { name, .. } => name,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogDef {
    #[serde(rename = "type")]
    pub kind: String,
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub extra: Vec<ExtraDef>,
}

impl CatalogDef {
    /// True when the catalog accepts the given extra (`search`, `genre`, `skip`).
    pub fn supports_extra(&self, name: &str) -> bool {
        self.extra.iter().any(|e| e.name == name)
    }

    /// True when the catalog can be shown without any extras, such as on Home.
    pub fn is_browsable(&self) -> bool {
        !self.extra.iter().any(|e| e.is_required)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtraDef {
    pub name: String,
    #[serde(default)]
    pub is_required: bool,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub options_limit: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestBehaviorHints {
    #[serde(default)]
    pub adult: bool,
    #[serde(default)]
    pub p2p: bool,
    #[serde(default)]
    pub configurable: bool,
    #[serde(default)]
    pub configuration_required: bool,
}

impl Manifest {
    /// Whether this addon can answer `resource` for an item of `kind` with `id`.
    ///
    /// Routing by type and ID prefix avoids sending requests to addons that
    /// can't answer them, which saves time on every title opened.
    pub fn supports(&self, resource: &str, kind: &str, id: &str) -> bool {
        if resource == "catalog" {
            return self.catalogs.iter().any(|c| c.kind == kind && c.id == id);
        }
        self.resources.iter().any(|r| {
            if r.name() != resource {
                return false;
            }
            let (types, prefixes) = match r {
                ResourceDef::Name(_) => (Some(&self.types), self.id_prefixes.as_ref()),
                ResourceDef::Detailed {
                    types, id_prefixes, ..
                } => (
                    types.as_ref().or(Some(&self.types)),
                    id_prefixes.as_ref().or(self.id_prefixes.as_ref()),
                ),
            };
            let type_ok = types.is_some_and(|t| t.iter().any(|t| t == kind));
            let prefix_ok = match prefixes {
                None => true,
                Some(p) if p.is_empty() => true,
                Some(p) => p.iter().any(|p| id.starts_with(p.as_str())),
            };
            type_ok && prefix_ok
        })
    }

    /// Catalogs that can be shown as rows without user input.
    pub fn browsable_catalogs(&self) -> impl Iterator<Item = &CatalogDef> {
        self.catalogs.iter().filter(|c| c.is_browsable())
    }

    /// Catalogs that accept a `search` extra.
    pub fn search_catalogs(&self) -> impl Iterator<Item = &CatalogDef> {
        self.catalogs.iter().filter(|c| c.supports_extra("search"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Manifest {
        serde_json::from_str(include_str!("../tests/fixtures/manifest_metadata.json")).unwrap()
    }

    #[test]
    fn parses_mixed_resource_shapes() {
        let m = fixture();
        assert_eq!(m.resources.len(), 2);
        assert_eq!(m.resources[0].name(), "catalog");
        assert_eq!(m.resources[1].name(), "meta");
    }

    #[test]
    fn routes_by_type_and_prefix() {
        let m = fixture();
        assert!(m.supports("meta", "movie", "tt2285752"));
        assert!(m.supports("meta", "series", "tt0903747"));
        assert!(!m.supports("meta", "movie", "kitsu:1"), "wrong id prefix");
        assert!(!m.supports("meta", "channel", "tt1"), "wrong type");
        assert!(
            !m.supports("stream", "movie", "tt2285752"),
            "resource not offered"
        );
        assert!(m.supports("catalog", "movie", "top"));
        assert!(!m.supports("catalog", "movie", "nope"));
    }

    #[test]
    fn finds_browsable_and_search_catalogs() {
        let m = fixture();
        let browsable: Vec<_> = m.browsable_catalogs().map(|c| c.id.as_str()).collect();
        assert_eq!(browsable, vec!["top", "top"]);
        let search: Vec<_> = m.search_catalogs().map(|c| c.kind.as_str()).collect();
        assert_eq!(search, vec!["movie", "series", "movie"]);
    }

    #[test]
    fn ignores_unknown_fields() {
        let json = r#"{"id":"x","version":"1.0.0","name":"X","resources":["stream"],
                       "types":["movie"],"somethingNew":{"a":1}}"#;
        let m: Manifest = serde_json::from_str(json).unwrap();
        assert!(m.supports("stream", "movie", "tt1"));
    }
}
