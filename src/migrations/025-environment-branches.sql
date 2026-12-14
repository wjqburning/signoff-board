-- A target environment name alone does not identify a Git branch.
ALTER TABLE projects ADD COLUMN environment_branches TEXT NOT NULL DEFAULT '{}'
    CHECK (json_valid(environment_branches) AND json_type(environment_branches) = 'object');
