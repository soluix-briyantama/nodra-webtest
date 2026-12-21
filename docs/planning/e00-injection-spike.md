# E00-S04 Injected recorder spike

Observed facts only. Raw data and harness were throwaway (`prototype/inject-spike/`, `prototype/results/inject.json`) and are not kept in the tree; values below are the record. Fixture: Angular app, one button `#ng-btn` with a signal counter, built with `ng build`.

## Method

Per browser, headless (`--headless=new`), temporary profile, no extension. Flattened CDP session on a target created with `Target.createTarget about:blank` + `Target.attachToTarget {flatten:true}` (no `Target.setAutoAttach`; single top-level page, no OOPIF tested). Steps: `Page.enable`, `Runtime.enable`, `Runtime.addBinding {name:"__nojBridge", executionContextName:"noj-agent"}`, `Page.addScriptToEvaluateOnNewDocument {source, worldName:"noj-agent", runImmediately:true}`. Source: capture-phase `click` listener on `document` that calls `__nojBridge(JSON.stringify({t:'click',tag,id,text}))`. Then `Page.navigate` to the Angular page, rect of `#ng-btn` via `Runtime.evaluate`, real click with `Input.dispatchMouseEvent` (mouseMoved, mousePressed, mouseReleased, left, clickCount 1) at the centre. The `Runtime.bindingCalled` `executionContextId` was checked against `Runtime.executionContextCreated` contexts with `auxData.type=="isolated"` and `name=="noj-agent"`. Round trip = clock from the first `Input.dispatchMouseEvent` call to receipt of `bindingCalled`, 20 clicks. Machine shared with other builds during the run.

## Results

| | Chrome 158.0.8127.109 | Edge 159.0.4402.55 |
|---|---|---|
| isolatedWorldSeesClick | true | true |
| bindingCall came from isolated context | true | true |
| mainWorldFallbackNeeded | false | false |
| payload | `{t:click, tag:BUTTON, id:ng-btn, text:Count}` | same |
| binding round trip median, isolated world (20 runs) | 16.6 ms | 16.8 ms |
| binding round trip median, main world (20 runs) | 16.8 ms | 16.9 ms |
| CSP `script-src 'none'`: injected script ran | true | true |
| CSP: binding fired (isolated / main world) | true / true | true / true |

Round-trip ranges in the final run (20 runs, isolated world): Chrome 14.6-17.7 ms; Edge 4.8-49.8 ms with outliers at 49.8, 28.9, 4.8 and 48.8 ms (the other 16 runs were 15.0-17.7 ms). Main world: Chrome 15.6-17.4 ms, Edge 14.4-18.9 ms. The steady value of about 16 ms is consistent with one 60 Hz frame in headless input dispatch [INFERENCE, not isolated]. Note: an earlier worker draft said "8.6 ms, 5.2 ms"; the JSON source says otherwise and the JSON values are used.

## Q-04 / SEC-19 answer

- Isolated world (`worldName:"noj-agent"`) observed the capture-phase `click` on `document` for a real `Input.dispatchMouseEvent` click on Angular's button, on both Chrome and Edge. No main-world fallback was needed.
- Binding in the isolated world: with `Runtime.addBinding` given `executionContextName:"noj-agent"`, the call came from the isolated context. Without `executionContextName` the binding also fired in this run and the call's `executionContextId` was also in the isolated context (`isolatedWithMainWorldBindingInIsolatedContext: true` in the JSON). So in these two browser versions the unnamed binding was visible to the isolated world too; the named form was used as the primary configuration.
- Scope not covered: only the `click` event, one top-level page, no iframes/OOPIFs, no password/input events, no `waitForDebuggerOnStart` auto-attach flow. Q-04 remains open for those.

## CSP observation

On `/csp.html` served with `Content-Security-Policy: script-src 'none'`, the script from `Page.addScriptToEvaluateOnNewDocument` ran in both browsers and the binding fired in both worlds. In the isolated-world run `globalThis.__tlInjected` read from the main world was `null` (expected: separate world); in the main-world run it was `1`.

## Quirks

- `Page.navigate` timed out once (30 s client timeout) in one run when other builds loaded the machine; later runs completed in about 10 s total.
- Chrome prints `Missing value path for key Software\Google\Chrome\Extensions\...` registry errors on stderr at start; harmless.
- Browser child processes (`--type=utility` network service) outlive `Session::kill()` of the parent briefly; the spike therefore stops every process whose command line contains the temp profile dir before deleting it, then lists any remaining. Final run printed `orphans[chrome]=` and `orphans[edge]=` (empty).
