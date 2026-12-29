//! Setting up an org (spec 6.9, decision 0011): what `scribant setup` does on the server's
//! machine before anyone can sign in.

use scribant_model::{EnrolmentCode, OrgId, PublicKey};
use scribant_store::{NewOrg, OrgSetup, Store};

use crate::secrets::{MasterKey, SecretsError, new_code};

/// A new org, with what its first Owner needs to enrol.
#[derive(Debug)]
pub struct CreatedOrg {
    /// The org, its root and its Owner.
    pub org: NewOrg,
    /// The Owner's enrolment code, shown once (spec 5.3).
    pub owner_code: EnrolmentCode,
    /// The org's signing key, whose fingerprint the Owner confirms at enrolment (spec 5.2).
    pub signing_key: PublicKey,
}

/// Creates an org reached at `host`, its signing key sealed with `master`, and its first
/// Owner with an enrolment code.
///
/// # Errors
/// If there is no randomness, or the store refuses (for example, the host name is taken).
pub async fn create_org(
    store: &Store,
    master: &MasterKey,
    host: &str,
    name: &str,
    owner_name: &str,
) -> Result<CreatedOrg, SecretsError> {
    let id = OrgId::generate();
    let signing_key = master.new_org_key(id)?;
    let public = signing_key.public_key.clone();
    let owner_code = new_code()?;
    let org = store
        .create_org(&OrgSetup {
            id,
            host,
            name,
            owner_name,
            signing_key,
            owner_code: owner_code.hash(),
        })
        .await?;
    Ok(CreatedOrg {
        org,
        owner_code,
        signing_key: public,
    })
}
