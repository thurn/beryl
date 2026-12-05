//! Reads the hub's frozen cost pages before cutting a family's batches.

use ignite_core::tipround::{
    TIP_COSTS_PAGE_SIZE, TipCosts, TipCostsPage, TipCostsPageRequest, TipCostsRequest,
};
use ignite_core::traits::{Error, Result};

use super::HubClient;

impl HubClient {
    pub(super) fn read_tip_costs(&self, request: &TipCostsRequest) -> Result<TipCosts> {
        let mut asked = TipCostsPageRequest {
            request: request.clone(),
            limit: Some(TIP_COSTS_PAGE_SIZE),
            after: None,
        };
        let first: TipCostsPage = self.post("/tips/costs", &asked)?;
        let mut costs = first.costs;
        let mut next = first.next_after;
        while let Some(after) = next {
            if costs
                .costs
                .last_key_value()
                .is_none_or(|(check, _)| check != after.check.as_str())
            {
                return Err(Error::Invalid(format!(
                    "invalid tip cost cursor for {}",
                    request.family
                )));
            }
            asked.after = Some(after.clone());
            let page: TipCostsPage = self.post("/tips/costs", &asked)?;
            if page.costs.claim_seconds.to_bits() != costs.claim_seconds.to_bits()
                || page
                    .costs
                    .costs
                    .first_key_value()
                    .is_none_or(|(check, _)| check.as_str() <= after.check.as_str())
                || page
                    .next_after
                    .as_ref()
                    .is_some_and(|cursor| cursor.frozen_at != after.frozen_at)
            {
                return Err(Error::Invalid(format!(
                    "invalid tip cost page after {}",
                    after.check
                )));
            }
            costs.costs.extend(page.costs.costs);
            next = page.next_after;
        }
        Ok(costs)
    }
}
