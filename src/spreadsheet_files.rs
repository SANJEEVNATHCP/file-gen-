pub use crate::file_store::{
    expires_at_unix, ArtifactLookupError, FileStore as SpreadsheetFileStore, ResultArtifact,
    UploadArtifact,
};

#[cfg(test)]
mod tests {
    use super::{ArtifactLookupError, SpreadsheetFileStore};

    #[test]
    fn allocates_paths_inside_a_unique_store_directory() {
        let store = SpreadsheetFileStore::new().expect("store should be created");
        let (id, path) = store
            .new_upload_id_and_path()
            .expect("upload path should be allocated");

        assert_eq!(path.parent(), Some(store.root()));
        assert_eq!(
            path.file_name().unwrap().to_string_lossy(),
            format!("{id}.input")
        );
    }

    #[test]
    fn unknown_upload_ids_are_not_found() {
        let store = SpreadsheetFileStore::new().expect("store should be created");

        assert!(matches!(
            store.upload("not-an-id"),
            Err(ArtifactLookupError::NotFound)
        ));
    }
}
