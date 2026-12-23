//! Delete file operations for Put.io API

use crate::client::PutioApiClient;
use crate::error::ClientResult;
use futures_util::future::BoxFuture;
use serde::Serialize;
use tracing::{debug, info};

/// Request body for deleting files
#[derive(Debug, Serialize)]
struct DeleteRequest {
    /// Comma-separated list of file IDs to delete
    file_ids: String,
}

impl PutioApiClient {
    /// Delete files from Put.io
    ///
    /// # Arguments
    ///
    /// * `file_ids` - Vector of file IDs to delete
    ///
    /// # Returns
    ///
    /// Result indicating success or failure
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use putio_sync_client::PutioApiClient;
    /// # async fn example() {
    /// let client = PutioApiClient::new("your_token".to_string());
    /// client.delete_files(vec![123, 456, 789]).await.unwrap();
    /// # }
    /// ```
    pub async fn delete_files(&self, file_ids: Vec<i64>) -> ClientResult<()> {
        if file_ids.is_empty() {
            info!("No files to delete");
            return Ok(());
        }

        let file_ids_str = file_ids
            .iter()
            .map(|id| id.to_string())
            .collect::<Vec<_>>()
            .join(",");

        debug!("Deleting files: {}", file_ids_str);

        let request = DeleteRequest {
            file_ids: file_ids_str,
        };

        let _response: serde_json::Value = self.post("/files/delete", &request).await?;

        info!("Successfully deleted {} file(s)", file_ids.len());
        Ok(())
    }

    /// Delete a folder and all its contents recursively
    ///
    /// This first lists all files in the folder, then deletes them all.
    ///
    /// # Arguments
    ///
    /// * `folder_id` - ID of the folder to delete
    ///
    /// # Returns
    ///
    /// Result indicating success or failure
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use putio_sync_client::PutioApiClient;
    /// # async fn example() {
    /// let client = PutioApiClient::new("your_token".to_string());
    /// client.delete_folder_recursive(123).await.unwrap();
    /// # }
    /// ```
    pub fn delete_folder_recursive(&self, folder_id: i64) -> BoxFuture<'_, ClientResult<()>> {
        Box::pin(async move {
            debug!("Deleting folder recursively: {}", folder_id);

            // Get folder info to check if it's actually a folder
            let file_response = self.get_file_details(folder_id).await?;
            let file = file_response.file;

            if !file.is_folder {
                // If it's a file, just delete it
                return self.delete_files(vec![folder_id]).await;
            }

            // List all contents of the folder
            let response = self.list_files(folder_id).await?;

            // Collect all file IDs (including subfolders)
            let mut all_ids = vec![];
            for file in response.files {
                if file.is_folder {
                    // Recursively delete subfolder
                    self.delete_folder_recursive(file.id.putio()?).await?;
                } else {
                    all_ids.push(file.id.putio()?);
                }
            }

            // Delete all files in current folder
            if !all_ids.is_empty() {
                self.delete_files(all_ids).await?;
            }

            // Finally, delete the folder itself
            self.delete_files(vec![folder_id]).await?;

            info!("Successfully deleted folder {}", folder_id);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::PutioApiClient as ApiClient;
    use mockito::Server;

    #[tokio::test]
    async fn test_delete_files() {
        let mut server = Server::new_async().await;

        let mock = server
            .mock("POST", "/files/delete")
            .match_header("authorization", "Bearer test_token")
            .match_header("content-type", "application/json")
            .match_body(mockito::Matcher::Json(serde_json::json!({
                "file_ids": "123,456"
            })))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(r#"{"status": "OK"}"#)
            .create_async()
            .await;

        let client = ApiClient::with_base_url("test_token".to_string(), server.url());
        let result = client.delete_files(vec![123, 456]).await;

        assert!(result.is_ok());
        mock.assert_async().await;
    }

    #[tokio::test]
    async fn test_delete_files_empty() {
        let client = ApiClient::new("test_token".to_string());
        let result = client.delete_files(vec![]).await;

        assert!(result.is_ok());
    }

    fn entry(id: i64, name: &str, folder: bool) -> String {
        format!(
            r#"{{"id":{id},"name":"{name}","size":1,"file_type":"{}","parent_id":null,
               "is_folder":{folder},"created_at":"2026-01-01T00:00:00"}}"#,
            if folder { "FOLDER" } else { "VIDEO" }
        )
    }

    fn listing(entries: &[String]) -> String {
        format!(
            r#"{{"status":"OK","files":[{}],"parent":{{"id":0,"name":"p","size":0,
               "file_type":"FOLDER","parent_id":null,"is_folder":true}}}}"#,
            entries.join(",")
        )
    }

    fn details(id: i64, folder: bool) -> String {
        format!(r#"{{"status":"OK","file":{}}}"#, entry(id, "x", folder))
    }

    /// No retries, so a failure answer is final
    fn client(url: String) -> ApiClient {
        ApiClient::with_base_url("test_token".to_string(), url).with_retry_policy(
            crate::client::RetryPolicy {
                max_attempts: 1,
                ..crate::client::RetryPolicy::default()
            },
        )
    }

    /// Expect exactly one delete of exactly these ids
    async fn expect_delete(server: &mut mockito::ServerGuard, ids: &str) -> mockito::Mock {
        server
            .mock("POST", "/files/delete")
            .match_body(mockito::Matcher::Json(
                serde_json::json!({ "file_ids": ids }),
            ))
            .with_body(r#"{"status":"OK"}"#)
            .expect(1)
            .create_async()
            .await
    }

    /// A delete of any other ids: must never happen
    async fn no_other_delete(server: &mut mockito::ServerGuard) -> mockito::Mock {
        server
            .mock("POST", "/files/delete")
            .with_body(r#"{"status":"OK"}"#)
            .expect(0)
            .create_async()
            .await
    }

    #[tokio::test]
    async fn a_folder_is_deleted_with_its_files_and_subfolders_and_nothing_else() {
        // 10/ holds files 11 and 12 and folder 13/, which holds file 14
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/files/10")
            .with_body(details(10, true))
            .create_async()
            .await;
        server
            .mock("GET", "/files/list?parent_id=10")
            .with_body(listing(&[
                entry(11, "a.mkv", false),
                entry(13, "Extras", true),
                entry(12, "b.mkv", false),
            ]))
            .create_async()
            .await;
        server
            .mock("GET", "/files/13")
            .with_body(details(13, true))
            .create_async()
            .await;
        server
            .mock("GET", "/files/list?parent_id=13")
            .with_body(listing(&[entry(14, "c.mkv", false)]))
            .create_async()
            .await;
        let deletes = [
            expect_delete(&mut server, "14").await,
            expect_delete(&mut server, "13").await,
            expect_delete(&mut server, "11,12").await,
            expect_delete(&mut server, "10").await,
        ];
        let other = no_other_delete(&mut server).await;

        client(server.url())
            .delete_folder_recursive(10)
            .await
            .unwrap();

        for d in &deletes {
            d.assert_async().await;
        }
        other.assert_async().await;
    }

    #[tokio::test]
    async fn a_file_id_deletes_only_that_file_without_listing() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/files/7")
            .with_body(details(7, false))
            .create_async()
            .await;
        let list = server
            .mock("GET", mockito::Matcher::Regex("^/files/list".into()))
            .expect(0)
            .create_async()
            .await;
        let delete = expect_delete(&mut server, "7").await;
        let other = no_other_delete(&mut server).await;

        client(server.url())
            .delete_folder_recursive(7)
            .await
            .unwrap();

        delete.assert_async().await;
        other.assert_async().await;
        list.assert_async().await;
    }

    #[tokio::test]
    async fn a_folder_that_cannot_be_listed_deletes_nothing() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/files/10")
            .with_body(details(10, true))
            .create_async()
            .await;
        server
            .mock("GET", "/files/list?parent_id=10")
            .with_status(500)
            .create_async()
            .await;
        let other = no_other_delete(&mut server).await;

        let result = client(server.url()).delete_folder_recursive(10).await;

        assert!(result.is_err());
        other.assert_async().await;
    }

    #[tokio::test]
    async fn a_failed_subfolder_delete_stops_before_the_parent_folder() {
        // 10/ holds file 11 and folder 13/, which holds file 14; deleting 14 fails
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/files/10")
            .with_body(details(10, true))
            .create_async()
            .await;
        server
            .mock("GET", "/files/list?parent_id=10")
            .with_body(listing(&[
                entry(13, "Extras", true),
                entry(11, "a.mkv", false),
            ]))
            .create_async()
            .await;
        server
            .mock("GET", "/files/13")
            .with_body(details(13, true))
            .create_async()
            .await;
        server
            .mock("GET", "/files/list?parent_id=13")
            .with_body(listing(&[entry(14, "c.mkv", false)]))
            .create_async()
            .await;
        let failing = server
            .mock("POST", "/files/delete")
            .match_body(mockito::Matcher::Json(
                serde_json::json!({ "file_ids": "14" }),
            ))
            .with_status(500)
            .expect(1)
            .create_async()
            .await;
        let other = no_other_delete(&mut server).await;

        let result = client(server.url()).delete_folder_recursive(10).await;

        assert!(result.is_err());
        failing.assert_async().await;
        other.assert_async().await;
    }

    #[tokio::test]
    async fn test_delete_single_file() {
        let mut server = Server::new_async().await;

        let mock = server
            .mock("POST", "/files/delete")
            .match_header("authorization", "Bearer test_token")
            .match_body(mockito::Matcher::Json(serde_json::json!({
                "file_ids": "123"
            })))
            .with_status(200)
            .with_body(r#"{"status": "OK"}"#)
            .create_async()
            .await;

        let client = ApiClient::with_base_url("test_token".to_string(), server.url());
        let result = client.delete_files(vec![123]).await;

        assert!(result.is_ok());
        mock.assert_async().await;
    }
}
