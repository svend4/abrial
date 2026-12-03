use serde::{Deserialize, Serialize};

/// Represents different permission levels in the system
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Permission {
    // Facts permissions
    ReadFacts,
    WriteFacts,
    DeleteFacts,

    // Knowledge Base permissions
    ReadKb,
    WriteKb,
    DeleteKb,

    // Relationships permissions
    ReadRelationships,
    WriteRelationships,
    DeleteRelationships,

    // Admin permissions
    Admin,
}

impl Permission {
    pub fn as_str(&self) -> &'static str {
        match self {
            Permission::ReadFacts => "read_facts",
            Permission::WriteFacts => "write_facts",
            Permission::DeleteFacts => "delete_facts",
            Permission::ReadKb => "read_kb",
            Permission::WriteKb => "write_kb",
            Permission::DeleteKb => "delete_kb",
            Permission::ReadRelationships => "read_relationships",
            Permission::WriteRelationships => "write_relationships",
            Permission::DeleteRelationships => "delete_relationships",
            Permission::Admin => "admin",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "read_facts" => Some(Permission::ReadFacts),
            "write_facts" => Some(Permission::WriteFacts),
            "delete_facts" => Some(Permission::DeleteFacts),
            "read_kb" => Some(Permission::ReadKb),
            "write_kb" => Some(Permission::WriteKb),
            "delete_kb" => Some(Permission::DeleteKb),
            "read_relationships" => Some(Permission::ReadRelationships),
            "write_relationships" => Some(Permission::WriteRelationships),
            "delete_relationships" => Some(Permission::DeleteRelationships),
            "admin" => Some(Permission::Admin),
            _ => None,
        }
    }
}

/// User role determines which permissions are granted
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UserRole {
    Admin,
    Editor,
    Viewer,
}

impl UserRole {
    /// Get default permissions for a role
    pub fn default_permissions(&self) -> Vec<Permission> {
        match self {
            UserRole::Admin => vec![
                Permission::ReadFacts,
                Permission::WriteFacts,
                Permission::DeleteFacts,
                Permission::ReadKb,
                Permission::WriteKb,
                Permission::DeleteKb,
                Permission::ReadRelationships,
                Permission::WriteRelationships,
                Permission::DeleteRelationships,
                Permission::Admin,
            ],
            UserRole::Editor => vec![
                Permission::ReadFacts,
                Permission::WriteFacts,
                Permission::ReadKb,
                Permission::WriteKb,
                Permission::ReadRelationships,
                Permission::WriteRelationships,
            ],
            UserRole::Viewer => vec![
                Permission::ReadFacts,
                Permission::ReadKb,
                Permission::ReadRelationships,
            ],
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            UserRole::Admin => "admin",
            UserRole::Editor => "editor",
            UserRole::Viewer => "viewer",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "admin" => Some(UserRole::Admin),
            "editor" => Some(UserRole::Editor),
            "viewer" => Some(UserRole::Viewer),
            _ => None,
        }
    }
}

/// Resource types that can be accessed
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResourceType {
    Fact,
    KnowledgeBase,
    Relationship,
}

/// Action types on resources
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionType {
    Read,
    Write,
    Delete,
}

impl ActionType {
    pub fn required_permission(&self, resource: &ResourceType) -> Permission {
        match (self, resource) {
            (ActionType::Read, ResourceType::Fact) => Permission::ReadFacts,
            (ActionType::Write, ResourceType::Fact) => Permission::WriteFacts,
            (ActionType::Delete, ResourceType::Fact) => Permission::DeleteFacts,
            (ActionType::Read, ResourceType::KnowledgeBase) => Permission::ReadKb,
            (ActionType::Write, ResourceType::KnowledgeBase) => Permission::WriteKb,
            (ActionType::Delete, ResourceType::KnowledgeBase) => Permission::DeleteKb,
            (ActionType::Read, ResourceType::Relationship) => Permission::ReadRelationships,
            (ActionType::Write, ResourceType::Relationship) => Permission::WriteRelationships,
            (ActionType::Delete, ResourceType::Relationship) => Permission::DeleteRelationships,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_role_permissions() {
        let admin_perms = UserRole::Admin.default_permissions();
        assert!(admin_perms.contains(&Permission::Admin));

        let editor_perms = UserRole::Editor.default_permissions();
        assert!(editor_perms.contains(&Permission::WriteFacts));
        assert!(!editor_perms.contains(&Permission::DeleteFacts));

        let viewer_perms = UserRole::Viewer.default_permissions();
        assert!(viewer_perms.contains(&Permission::ReadFacts));
        assert!(!viewer_perms.contains(&Permission::WriteFacts));
    }

    #[test]
    fn test_permission_string_conversion() {
        assert_eq!(Permission::ReadFacts.as_str(), "read_facts");
        assert_eq!(Permission::from_str("read_facts"), Some(Permission::ReadFacts));
        assert_eq!(Permission::from_str("invalid"), None);
    }

    #[test]
    fn test_action_required_permission() {
        let perm = ActionType::Write.required_permission(&ResourceType::Fact);
        assert_eq!(perm, Permission::WriteFacts);

        let perm = ActionType::Delete.required_permission(&ResourceType::KnowledgeBase);
        assert_eq!(perm, Permission::DeleteKb);
    }
}
