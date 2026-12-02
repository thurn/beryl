//! A fleet machine's requests for delegated commands ([`DelegateHub`]), on the private listener.

use ignite_core::protocol::delegation::{
    DELEGATIONS_ROUTE, DelegationAsk, DelegationJob, NEXT_ROUTE,
};
use ignite_core::traits::Result;

use super::HubClient;
use super::response::decode;
use crate::delegate::DelegateHub;

impl DelegateHub for HubClient {
    fn next(&self, ask: &DelegationAsk) -> Result<Option<DelegationJob>> {
        self.post(NEXT_ROUTE, ask)
    }

    fn finish(&self, id: &str, body: &[u8]) -> Result<()> {
        let path = format!("{DELEGATIONS_ROUTE}/{id}");
        let url = format!("{}{path}", self.base);
        let answer = self.with_retries(&path, None, || {
            self.authorized(self.agent.put(&url))
                .header("Content-Type", "application/octet-stream")
                .send(body)
        })?;
        let _: serde_json::Value = decode(&path, &self.ok(&path, answer)?.body)?;
        Ok(())
    }
}
