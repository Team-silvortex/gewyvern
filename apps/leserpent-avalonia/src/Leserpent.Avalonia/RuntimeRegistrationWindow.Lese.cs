internal sealed partial class RuntimeRegistrationWindow
{
    private bool registrationClosed;
    private bool productOwnerLost;
    private ulong? productRevisionAtInspect;
    private RemoteRegistrationPlan? confirmedPlan;

    internal Func<bool>? ProductOwnerCurrent { get; set; }
    internal ulong? ProductExpectedRevision { get; set; }
    internal bool LeseApplyUncertain { get; private set; }

    private bool IsProductRequest => ProductOwnerCurrent != null || ProductSample != null;
    private bool ProductStopped => productOwnerLost
        || (IsProductRequest && LeseApplyUncertain && !operationInFlight);

    // Once the owner or the selected revision is lost, a later availability
    // notification must not restore authorization for this dialog.
    private bool CheckProductOwner()
    {
        if (registrationClosed || ProductStopped) return false;
        if (ProductOwnerCurrent is not { } current) return true;
        try
        {
            productRevisionAtInspect ??= ProductExpectedRevision;
            if (current() && !registrationClosed
                && (mode != RemoteRegistrationMode.Update
                    || ProductExpectedRevision is > 0
                        && ProductExpectedRevision == productRevisionAtInspect
                        && (details == null || details.Revision == ProductExpectedRevision)
                        && (plan == null || plan.ExpectedRevision == ProductExpectedRevision)))
                return true;
        }
        catch (Exception)
        {
            // A failed owner check is not permission to proceed.
        }
        productOwnerLost = true;
        UpdateActions();
        return false;
    }

    private bool MatchesProductPlan(RemoteRegistrationPlan reviewed) =>
        reviewed.Mode == mode && !string.IsNullOrWhiteSpace(reviewed.CommandId)
        && reviewed.PlannedRevision > 0
        && (mode == RemoteRegistrationMode.Register
            ? reviewed.ExpectedRevision == null
            : reviewed.Intent.RuntimeId == runtimeIdToEdit && details != null
                && reviewed.ExpectedRevision == details.Revision
                && reviewed.PlannedRevision > details.Revision
                && (ProductOwnerCurrent == null || details.Revision == ProductExpectedRevision
                    && details.Revision == productRevisionAtInspect));

    private static bool MatchesReviewedResult(RemoteRegistrationPlan reviewed, RemoteRegistrationResult result) =>
        result.CommandId == reviewed.CommandId && result.Mode == reviewed.Mode
        && result.RuntimeId == reviewed.Intent.RuntimeId && result.Revision >= reviewed.PlannedRevision;

    // ShowDialog returns the actual immutable receipt, not an equivalent copy.
    // The owner callback is no longer valid after the modal window closes.
    internal bool LeseCanConfirm(RemoteRegistrationResult result) =>
        registrationClosed && !LeseApplyUncertain && !productOwnerLost
        && completed != null && ReferenceEquals(result, completed)
        && confirmedPlan is { } reviewed && ReferenceEquals(reviewed, plan)
        && MatchesProductPlan(reviewed) && MatchesReviewedResult(reviewed, result);
}
