//! Management actions an Agent proposes, the user decides and the Host settles.
use super::*;

impl ManagementAgent {
    #[cfg(test)]
    pub(crate) fn test_begin_action_turn(&self, generation: &str) -> String {
        let run = self.exact(generation).unwrap();
        let mut s = state(&run.shared);
        s.phase = Phase::Running;
        let turn = uuid::Uuid::new_v4().to_string();
        s.turn = Some(turn.clone());
        turn
    }

    pub(crate) fn propose_action(
        &self,
        generation: &str,
        action: ManagementAction,
    ) -> Result<Value, ManagerError> {
        let run = self.exact(generation)?;
        let mut s = state(&run.shared);
        if !matches!(s.phase, Phase::Running | Phase::Queued) || s.mcp_token.is_none() {
            return Err(ManagerError::State);
        }
        let turn = s.turn.clone().ok_or(ManagerError::State)?;
        let proposal = s
            .actions
            .propose(&turn, action)
            .map_err(|_| ManagerError::State)?;
        s.notify_changed();
        Ok(proposal)
    }

    pub(crate) fn set_action_dispatch_instructions(
        &self,
        generation: &str,
        id: &str,
        instructions: Option<String>,
    ) {
        let Ok(run) = self.exact(generation) else {
            return;
        };
        let mut s = state(&run.shared);
        s.actions.set_dispatch_instructions(id, instructions);
        s.notify_changed();
    }

    pub(crate) fn action_status(&self, generation: &str, id: &str) -> Result<Value, ManagerError> {
        let run = self.exact(generation)?;
        state(&run.shared)
            .actions
            .status(id)
            .ok_or(ManagerError::Stale)
    }

    pub(crate) fn decide_action(
        &self,
        generation: &str,
        turn: &str,
        id: &str,
        approved: bool,
    ) -> Result<Decision, ManagerError> {
        self.decide_action_with_source(generation, turn, id, approved, "userReview")
    }

    pub(crate) fn decide_action_with_source(
        &self,
        generation: &str,
        turn: &str,
        id: &str,
        approved: bool,
        authorization_source: &'static str,
    ) -> Result<Decision, ManagerError> {
        let run = self.exact(generation)?;
        let mut s = state(&run.shared);
        if !matches!(s.phase, Phase::Ready | Phase::Running | Phase::Queued)
            || s.mcp_token.is_none()
            || s.turn.as_deref().is_some_and(|current| current != turn)
        {
            return Err(ManagerError::State);
        }
        let decision = s
            .actions
            .decide_with_source(id, turn, approved, authorization_source)
            .map_err(|_| ManagerError::Stale)?;
        if let Decision::Declined(receipt) = &decision {
            s.push(json!({"kind":"managementActionResult","actionId":id,"status":"declined","receipt":receipt}));
        }
        s.notify_changed();
        Ok(decision)
    }

    pub(crate) fn settle_action(
        &self,
        generation: &str,
        id: &str,
        outcome: Outcome,
    ) -> Result<Value, ManagerError> {
        let run = self.exact(generation)?;
        let mut s = state(&run.shared);
        let result = s
            .actions
            .settle(id, outcome)
            .map_err(|_| ManagerError::Stale)?;
        s.push(json!({"kind":"managementActionResult","actionId":id,"status":result["status"],"receipt":result}));
        s.notify_changed();
        Ok(result)
    }

    #[cfg(test)]
    pub(crate) fn test_end_turn(&self, generation: &str) {
        let run = self.exact(generation).unwrap();
        let mut s = state(&run.shared);
        s.phase = Phase::Ready;
        s.turn = None;
    }
}
