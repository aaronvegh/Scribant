//! Files kept as a library (spec 8.4, decision 0109): the user's My files, a file's versions
//! listed and restored, the check-out lock, and who has access to an object.
//!
//! Each of these asks the server, so needs the device to be online: a version restored or a
//! file checked out must be decided there, before anyone else adds a version. What they change
//! reaches the device by sync, as any change does. Folders are ordinary objects, made and moved
//! through the outbox like any other.

use scribant_model::{ObjectId, builtin};
use scribant_proto::convert;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::client::{Account, parse_id};
use crate::error::{ClientError, Result};
use crate::mutation::Op;
use crate::outbox::rfc3339;
use crate::view::{AccessView, FileVersionView};

fn protocol(error: impl std::fmt::Display) -> ClientError {
    ClientError::Protocol(error.to_string())
}

pub(crate) fn uuid(data: &[u8]) -> Result<String> {
    Ok(convert::uuid(data).map_err(protocol)?.to_string())
}

/// Which call on a file.
#[derive(Debug, Clone, Copy)]
enum Lock {
    Out,
    In,
}

impl Account {
    /// Makes a folder named `name` in a space, My files or another folder, through the outbox,
    /// so it works offline. Returns its id.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if `parent` is not an id or the name is empty;
    /// [`ClientError::Storage`] if the outbox cannot be written.
    pub async fn create_folder(&self, parent: &str, name: &str) -> Result<String> {
        let parent = parse_id(parent)?;
        let name = name.trim();
        if name.is_empty() {
            return Err(ClientError::NotAllowed("a folder needs a name".into()));
        }
        let object = ObjectId::from_uuid(Uuid::now_v7());
        self.enqueue(Op::Create {
            object,
            type_name: builtin::folder().as_str().to_owned(),
            parent,
            body: json!({ "name": name }),
            owner: None,
            inherits: true,
            classification: None,
            retention_class: None,
        })
        .await?;
        Ok(object.to_string())
    }

    /// The user's My files: held on the device once it has synced, otherwise made by the
    /// server if they have none yet, which needs the device to be online. Asked for, it counts
    /// as opened, so the device keeps it and Docs' navigation names it (decision 0184).
    ///
    /// # Errors
    /// [`ClientError::Network`] when offline and the device holds none.
    pub async fn my_files(&self) -> Result<String> {
        self.handle
            .call_async(move |shared| async move {
                let user = shared.view()?.user;
                let held =
                    shared.with_store(|s| s.objects_of_type(builtin::my_files().as_str()))?;
                if let Some(mine) = held
                    .iter()
                    .find(|o| o.body.get("user").and_then(Value::as_str) == Some(user.as_str()))
                {
                    return Ok(mine.id.to_string());
                }
                let files = shared.files_online()?;
                let response = files.my_files_request().send().promise.await?;
                let mine =
                    convert::uuid(response.get()?.get_container()?.get_id()?).map_err(protocol)?;
                shared.opened(ObjectId::from_uuid(mine))?;
                Ok(mine.to_string())
            })
            .await
    }

    /// A file's versions, newest first, from the server.
    ///
    /// # Errors
    /// [`ClientError::Network`] when offline; [`ClientError::Refused`] if the user cannot view
    /// the file.
    pub async fn file_versions(&self, file: &str) -> Result<Vec<FileVersionView>> {
        let file = parse_id(file)?;
        self.handle
            .call_async(move |shared| async move {
                let files = shared.files_online()?;
                let mut request = files.versions_request();
                request.get().set_file(file.as_uuid().as_bytes());
                let response = request.send().promise.await?;
                let mut versions = Vec::new();
                for v in response.get()?.get_versions()? {
                    versions.push(FileVersionView {
                        version: v.get_version(),
                        name: convert::text(v.get_name()?).map_err(protocol)?,
                        media_type: convert::text(v.get_media_type()?).map_err(protocol)?,
                        size: v.get_size(),
                        by: uuid(v.get_by()?)?,
                        at: rfc3339(convert::from_micros(v.get_at()).map_err(protocol)?),
                        restored_from: match v.get_restored_from() {
                            0 => None,
                            from => Some(from),
                        },
                        thumbnail: v.get_thumbnail(),
                    });
                }
                Ok(versions)
            })
            .await
    }

    /// Makes an earlier version of a file current again, as a new version with its content.
    ///
    /// # Errors
    /// [`ClientError::Network`] when offline; [`ClientError::Refused`] if the user may not
    /// edit the file, someone else has it checked out, or there is no such earlier version.
    pub async fn restore_file_version(&self, file: &str, version: u32) -> Result<()> {
        let file = parse_id(file)?;
        self.handle
            .call_async(move |shared| async move {
                let files = shared.files_online()?;
                let mut request = files.restore_request();
                request.get().set_file(file.as_uuid().as_bytes());
                request.get().set_version(version);
                request.send().promise.await?;
                Ok(())
            })
            .await
    }

    /// Checks a file out to the user, so that only they add versions until they check it in.
    ///
    /// # Errors
    /// [`ClientError::Network`] when offline; [`ClientError::Refused`] if the user may not
    /// edit the file or someone else has it.
    pub async fn check_out_file(&self, file: &str) -> Result<()> {
        self.lock(file, Lock::Out).await
    }

    /// Checks a file in: the user's own, or anyone's if they may manage the file.
    ///
    /// # Errors
    /// [`ClientError::Network`] when offline; [`ClientError::Refused`] if the user may not.
    pub async fn check_in_file(&self, file: &str) -> Result<()> {
        self.lock(file, Lock::In).await
    }

    async fn lock(&self, file: &str, which: Lock) -> Result<()> {
        let file: ObjectId = parse_id(file)?;
        self.handle
            .call_async(move |shared| async move {
                let files = shared.files_online()?;
                match which {
                    Lock::Out => {
                        let mut request = files.check_out_request();
                        request.get().set_file(file.as_uuid().as_bytes());
                        request.send().promise.await?;
                    }
                    Lock::In => {
                        let mut request = files.check_in_request();
                        request.get().set_file(file.as_uuid().as_bytes());
                        request.send().promise.await?;
                    }
                }
                Ok(())
            })
            .await
    }

    /// Everyone with access to an object through a grant, for the sharing dialog: the grants on
    /// each container it inherits from, outermost first, then its own. Each grant's `object`
    /// says where it comes from; the object's owner holds everything besides.
    ///
    /// # Errors
    /// [`ClientError::Network`] when offline; [`ClientError::Refused`] if the user cannot view
    /// the object.
    pub async fn who_has_access(&self, object: &str) -> Result<Vec<AccessView>> {
        let object = parse_id(object)?;
        self.handle
            .call_async(move |shared| async move {
                let objects = shared.online()?;
                let mut request = objects.access_request();
                request.get().set_id(object.as_uuid().as_bytes());
                let response = request.send().promise.await?;
                response
                    .get()?
                    .get_grants()?
                    .iter()
                    .map(|a| {
                        Ok(AccessView {
                            grant: crate::wire::grant(a.get_grant()?)?,
                            capped: a.get_capped(),
                        })
                    })
                    .collect()
            })
            .await
    }
}
