//! The cloud launcher's requests ([`CloudHub`]), all on the private listener.

use ignite_core::ids::TicketId;
use ignite_core::protocol::cloud::{
    CloudLaunch, CloudLaunchRequest, CloudRoutine, CloudSessionRegister, CloudSessionRegistered,
    CloudSessionRelease, CloudSessionReleased, CloudStatus, LAUNCHES_ROUTE, RELEASE_ROUTE,
    ROUTINES_ROUTE, SESSIONS_ROUTE,
};
use ignite_core::protocol::hub::{MachineFree, NextReply};
use ignite_core::protocol::tickets::TicketDetail;
use ignite_core::traits::{Error, Hub, Result};

use super::HubClient;
use super::response::decode;
use crate::cloud_launch::CloudHub;

impl CloudHub for HubClient {
    fn next(&self, free: &MachineFree) -> Result<NextReply> {
        self.post("/next", free)
    }

    fn launch(&self, request: &CloudLaunchRequest) -> Result<CloudLaunch> {
        self.post(LAUNCHES_ROUTE, request)
    }

    fn register(&self, register: &CloudSessionRegister) -> Result<CloudSessionRegistered> {
        self.post(SESSIONS_ROUTE, register)
    }

    fn release(&self, release: &CloudSessionRelease) -> Result<CloudSessionReleased> {
        self.post(RELEASE_ROUTE, release)
    }

    fn routine(&self, tier: &str) -> Result<Option<CloudRoutine>> {
        match self.get(&format!("{ROUTINES_ROUTE}{tier}"), &[]) {
            Err(Error::NotFound(_)) => Ok(None),
            reply => reply.map(Some),
        }
    }

    fn set_routine(&self, tier: &str, routine: &CloudRoutine) -> Result<()> {
        let path = format!("{ROUTINES_ROUTE}{tier}");
        let bytes = serde_json::to_vec(routine).map_err(|e| Error::Invalid(e.to_string()))?;
        let url = format!("{}{path}", self.base);
        let answer = self.with_retries(&path, None, || {
            self.authorized(self.agent.put(&url))
                .header("Content-Type", "application/json")
                .send(&bytes[..])
        })?;
        let _: CloudRoutine = decode(&path, &self.ok(&path, answer)?.body)?;
        Ok(())
    }

    fn status(&self) -> Result<CloudStatus> {
        Ok(self.fleet_view()?.cloud.unwrap_or_default())
    }

    fn ticket(&self, ticket: &TicketId) -> Result<TicketDetail> {
        Hub::ticket(self, ticket)
    }
}
