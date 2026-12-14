use crate::{Priority, Severity, TaskSchedule};
use serde::Deserialize;

#[derive(Clone, Copy)]
pub enum Editor {
    Human,
    Agent,
}

impl Editor {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Human => "Human",
            Self::Agent => "Agent",
        }
    }
}

// Serde normally treats both an omitted field and an explicit null as None.
// In a patch only the explicit null should remove an existing value.
pub(crate) fn nullable<'de, D, T>(de: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(de).map(Some)
}

#[derive(Clone, Default, Deserialize, PartialEq)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct TaskPatch {
    pub title: Option<String>,
    pub description: Option<String>,
    pub criteria: Option<Vec<String>>,
    #[serde(default, deserialize_with = "nullable")]
    pub project_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "nullable")]
    pub branch: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    pub pr_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    pub session_url: Option<Option<String>>,
    pub priority: Option<Priority>,
    pub tags: Option<Vec<String>>,
    pub schedule: Option<TaskSchedule>,
}

#[derive(Default, Deserialize, PartialEq)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct DefectPatch {
    pub title: Option<String>,
    pub description: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub project_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "nullable")]
    pub severity: Option<Option<Severity>>,
}

#[derive(Default, Deserialize, PartialEq)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ProjectPatch {
    pub name: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub repository: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    pub default_branch: Option<Option<String>>,
    pub target_environments: Option<Vec<String>>,
    /// Replace the environment-to-branch map. Omit to keep mappings for retained targets.
    pub environment_branches: Option<std::collections::BTreeMap<String, String>>,
    pub notes: Option<String>,
}
