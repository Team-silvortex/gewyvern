# Leserpent native instance panels and Lese

**Since 2.10.1, start in the Hub.** Open the daemon that owns the fleet. Each Gewyvern card
contains its own native controls. Check the instance ID and revision, not just
the display name. **New diagnostic session** asks Orchestra to create a work
session for that card. It does not log in or run a job. **Unregister** is
a separate, single-instance decision: check the owner and type that exact ID
in the native prompt. It is not service retirement. A narrow window scrolls
the toolbar separately so the list stays in reach.

The Hub is the entry point, the daemon supplies the fleet, and the runtime is
the target of that panel. No browser, WebView or global "current runtime" is
required. Keep the existing Web surface separate. The older operation ID
`rust-web-console` means the same session handoff; do not count it twice.

## Try a read without a daemon

Use the matching `Leserpent.Avalonia`, `leserpent-lese` and `leserpentd`
executables together. `--verify-desktop-lese --stdio` opens a disposable
native Hub with synthetic data. `--desktop-lese` operates the normal Hub
instead. The disposable fleet shows an **Isolated sample** message instead
of a real credential source and does not show a CA fingerprint. The regular
graphical launcher exposes neither channel.

Read the initial `ready` line. Send **one** JSON line at a time, substituting
the immediately preceding reply's `next_request_id` every time. The following
example starts on the disposable Hub. Choose the non-local card there; do
not guess from the order on a real fleet.

1. Use a current `cards[].card`, not a row, for the normal desktop command:

   ```json
   {"schema_version":1,"request_id":"<next_request_id>","source":"fn main() = hub.open_daemon(card: \"<card>\")"}
   ```

2. Check `action: "hub-open-daemon"`, `status: "applied"` and the matching
   `destination` with `kind: "daemon"` and `state: "open"`. Opening alone
   offers no product controls. Ask for the product view:

   ```json
   {"schema_version":1,"request_id":"<next_request_id>","profile":"product","observe":true}
   ```

3. If `product.actions` contains `health`, request one fresh read:

   ```json
   {"schema_version":1,"request_id":"<next_request_id>","profile":"product","source":"fn main() = authority.health()"}
   ```

   Expect `product_result.outcome: "ready"` for the sample. A missing
   `saturated` value is not proof of an idle queue. To read the sample's
   history, take a fresh handle from `product.rows` in this last response:

   ```json
   {"schema_version":1,"request_id":"<next_request_id>","profile":"product","source":"fn main() = orchestra.history(row: \"<row>\")"}
   ```

**Try switching between the GUI and Lese.** In that isolated sample, open
**New diagnostic session** on the card, check the ID and revision, then
choose **Cancel**. The card says **No request was sent**. The previous offer
is stale even though the same card is still there. A read using that offer
returns `stale`. Observe again with the latest `next_request_id`; use the new
offer for the next read. Do not repeat a write to find out whether it ran.

`window: "blocked"` still disables ordinary desktop commands in that child
window. Only a non-null `product` offers the listed visits in this profile.
A different window that happens to show the same instance is not a substitute.
With the Orchestra workspace open, use its current selection; close it in the
GUI to return to the per-card session and unregister actions. A preview or an
unrelated window can leave no offer at all.

## What a visit means

`leserpentd --product-catalog` describes these 17 proposals. The other
[nine existing mappings](leserpent-gui-function-chains.md#lese-action-parity)
are domain and presentation calls, not extra calls accepted on this channel.
`leserpentd product-plan-v1` takes just `schema_version`, `request_id` and
`source` from stdin. It validates one direct literal call and exits without
starting the service. A `planned` response is not an execution receipt.

| Surface | Call in `fn main() = ...` | Evidence in `product_result` |
| --- | --- | --- |
| Daemon | `authority.health()` | `ready`, ownership and optional saturation |
| Daemon | `runtime.unregistration_receipt(command_id: "...")` | `present` or `missing` in retained history; a failed lookup is neither |
| Fleet | `leselang.export_refresh(row: "...")` | `preview` in a read-only window; no automatic write or execution |
| Orchestra | `orchestra.plan_catalog(row: "...")` | `catalog` and plan count |
| Orchestra | `orchestra.history(row: "...")` | `history`, first page count and whether there is more |
| Selected plan | `orchestra.request_run()` | `queued`, not completed |
| Selected run | `orchestra.request_cancel()` | `cancelled` for a queued run |
| Selected run | `orchestra.request_retry()` | `queued` for the retry |
| Selected run | `orchestra.request_delete()` | `deleted` and cleanup count |
| Fleet | `runtime.request_register()` | `registered` after manual registration |
| Fleet | `runtime.request_registration_update(row: "...")` | `updated` for that registration |
| Instance | `orchestra.request_session(row: "...")` | `session_created`, not a login or a job result |
| Instance | `runtime.request_unregister(row: "...")` | `unregistered` for that ID and revision only |
| Advanced Hub | `lifecycle.request_bootstrap()` | Initial phase, not deployment completion |
| Advanced Hub | `lifecycle.request_provision()` | Initial phase, not service readiness |
| Advanced Hub | `lifecycle.request_retire_runtime()` | Initial phase, not proof of retirement |
| Advanced Hub | `lifecycle.request_retire_daemon()` | Initial phase, not proof of retirement |

- The first five are reads. All twelve `request_` calls need a human decision.
  Lese cannot fill or approve these dialogs. An advanced Hub form belongs
  to the user. Its first submission can be attributed to a visit for up to
  five minutes; a subsequent manual action does not renew that visit.
  The disposable standard-I/O sample does not offer these lifecycle forms.
- A view contains at most 128 eligible rows in filtered order. `truncated`
  flags more. A row is `r` followed by 32 lowercase hex digits, **not** a
  runtime ID. For the two per-card actions check `panel_enabled` at the
  same position as that row as well as `actions`. Another panel can remain
  available while a removed row awaits a fresh snapshot. Do not infer identity
  across replies from a position. Never guess which instance a user means.
- Refresh the view after intervention. Every reply rotates the next ID, even
  after a refusal. Do not save handles for reuse, pipeline, pass `start_only`
  or send a confirmation flag. Limit each frame to 8,192 bytes and the source
  to 1,024 UTF-8 bytes. A receipt lookup takes a known command ID of 1–128
  ASCII letters, digits or `-_.:`. The visible operator can check the ID on
  the status bar. The program receives no command ID, session ID or script.
- Check `status` and `outcome` together. `applied` with outcome `cancelled`
  reports an actual queued-run cancellation; status `cancelled` reports a
  declined or dismissed request. `requested` reports an initial acknowledgement.
  `stale`, `disabled` or `superseded` are not success. After `unknown` or a
  missing receipt, stop, reconcile the record and do not automatically retry.

See the [local product receipts](../project/status/evidence/leserpent_product_lese_20270101.json),
the [native verification guide](development.md#saved-evidence-iteration)
and the [desktop channel reference](../apps/leserpent-lese/README.md#desktop-actions).
Inventory coverage does not establish installed-app, live-service or browser
acceptance.
