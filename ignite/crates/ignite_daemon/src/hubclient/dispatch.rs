//! Requests for machine registration, heartbeats and ticket claims.

use ignite_core::protocol::hub::{
    AdhocClaim, Close, Heartbeat, HeartbeatReply, MachineRegister, MachineRegistered, Release,
    ReportFiled, TicketBrief,
};
use ignite_core::traits::Result;

use super::HubClient;

impl HubClient {
    /// `POST /machines/register`.
    pub fn register(&self, machine: &MachineRegister) -> Result<MachineRegistered> {
        self.post("/machines/register", machine)
    }

    pub(crate) fn fleet_view(&self) -> Result<ignite_core::fleet::FleetView> {
        self.get("/fleet", &[])
    }

    /// `POST /machines/heartbeat`.
    pub fn heartbeat(&self, heartbeat: &Heartbeat) -> Result<HeartbeatReply> {
        self.post("/machines/heartbeat", heartbeat)
    }

    /// `POST /claims` with a summary: files an `adhoc` ticket and claims it.
    pub fn claim_adhoc(&self, claim: &AdhocClaim) -> Result<TicketBrief> {
        self.post("/claims", claim)
    }

    /// `POST /release`: gives a held ticket back with its note and saved branch.
    pub fn release(&self, release: &Release) -> Result<()> {
        let _: serde_json::Value = self.post("/release", release)?;
        Ok(())
    }

    /// `POST /close`: closes a held ticket without a landing.
    pub fn close(&self, close: &Close) -> Result<()> {
        let _: serde_json::Value = self.post("/close", close)?;
        Ok(())
    }

    /// Tells the hub that a drive holding this machine's trees does not answer.
    pub fn storage_stuck(
        &self,
        report: &ignite_core::protocol::machine_state::StorageStuck,
    ) -> Result<ReportFiled> {
        self.post("/machines/storage-stuck", report)
    }
}
