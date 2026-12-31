#!/usr/bin/env bash
# Seed the ACME AEB demo repository through the public CLI only.
# Everything below is ordinary user workflow: no database, no fixtures.
set -euo pipefail

BIN="${TESSAGRAPH:-./target/debug/tessagraph}"
DEMO="${1:-examples/acme-aeb}"

rm -rf "$DEMO"
A() { "$BIN" --root "$DEMO" "$@"; }

A init "ACME AEB Brake Controller" --key ACME >/dev/null
approve() { A status "$1" in_review >/dev/null; A status "$1" approved >/dev/null; }
verify()  { A status "$1" in_review >/dev/null; A status "$1" approved >/dev/null; A status "$1" implemented >/dev/null; A status "$1" verified >/dev/null; }

# ---------------------------------------------------------------- requirements
A new requirement "Detect stationary vehicles in the ego lane" --doc SRS --section "2.1 Threat detection" --owner perception -a priority=must -a verification=test -a asil=B >/dev/null
cat >> "$DEMO/items/REQ-0001.md" <<'EOF'

The AEB function shall detect a **stationary vehicle** in the ego lane at closing speeds between 20 and 80 km/h, in daylight and dry weather, with a probability of detection of at least 0.99 over 10 000 trials.

Detection shall be confirmed within 250 ms of the object entering the 60 m corridor. Confirmation is based on radar tracks fused with camera geometry (see [[ARC-0001]]); a single-sensor detection shall not confirm a threat on its own.

Verification is performed in closed loop on the HIL bench by [[TC-0001]].
EOF

A new requirement "Trigger emergency braking within 120 ms" --doc SRS --section "2.1 Threat detection" --owner controls -a priority=must -a verification=test -a asil=B >/dev/null
cat >> "$DEMO/items/REQ-0002.md" <<'EOF'

Once a threat is confirmed, the function shall request a deceleration of at least 0.8 g within **120 ms**, measured from the confirmation timestamp to the first brake-pressure command on the CAN bus.

The latency budget is allocated as 40 ms for fusion, 30 ms for the safety supervisor, 20 ms for the actuator interface and 30 ms of margin. Any overrun shall be reported as a diagnostic event.

Verification: [[TC-0002]].
EOF

A new requirement "Issue a two-stage warning before braking" --doc SRS --section "2.2 Driver interaction" --owner hmi -a priority=should -a verification=test >/dev/null
cat >> "$DEMO/items/REQ-0003.md" <<'EOF'

Before an automatic intervention the function shall emit a *stage 1* acoustic and visual warning at least 0.4 s ahead of the brake request, and a *stage 2* haptic brake-pedal pulse concurrent with the request.

The two stages shall remain distinguishable at 120 km/h cabin noise levels. Suppression of the warning by the driver shall not suppress the braking.

Verification: [[TC-0003]].
EOF

A new requirement "Degrade to passive mode on sensor plausibility failure" --doc SRS --section "2.3 Safety concept" --owner safety -a priority=must -a verification=test -a asil=B >/dev/null
cat >> "$DEMO/items/REQ-0004.md" <<'EOF'

When the plausibility monitor detects a disagreement between radar and camera beyond the calibrated envelope, the function shall transition to **passive mode** within two cycles and inhibit automatic braking until a plausibility reset is observed.

The transition shall be latched, recorded in non-volatile memory, and surfaced to the driver through the cluster telltale `AEB OFF`.

Verification: [[TC-0004]].
EOF

A new requirement "Limit deceleration on wet asphalt" --doc SRS --section "2.3 Safety concept" --owner safety -a priority=must -a verification=test -a asil=B >/dev/null
cat >> "$DEMO/items/REQ-0005.md" <<'EOF'

On wet asphalt (friction coefficient 0.5 ± 0.1) the requested deceleration shall not exceed **0.35 g** unless wheel-slip estimation confirms available grip above 0.6.

This requirement derives from the actuation requirement [[REQ-0002]]: the 0.8 g target only applies on high-friction surfaces.

Verification: [[TC-0005]].
EOF

A new requirement "Record the last 5 s of sensor data before an intervention" --doc SRS --section "2.4 Evidence" --owner platform -a priority=must -a verification=test >/dev/null
cat >> "$DEMO/items/REQ-0006.md" <<'EOF'

The event data recorder shall persist a **circular buffer of at least 5 s** of raw radar and camera metadata preceding every automatic intervention, together with the confirmation timestamp and the deceleration request.

Records shall survive power loss within 200 ms of the event and be readable over the diagnostic interface without specialised tooling.

Verification: [[TC-0006]].
EOF

A new requirement "Publish brake requests at 100 Hz" --doc SRS --section "2.5 Interfaces" --owner platform -a priority=must -a verification=test >/dev/null
cat >> "$DEMO/items/REQ-0007.md" <<'EOF'

The brake request shall be published on the chassis CAN bus at **100 Hz** with a worst-case jitter below 2 ms at 70 % bus load, using the `AEB_BrkReq` frame defined in the DBC baseline.

Loss of three consecutive frames shall be detected by the actuator within 40 ms and treated as a zero request.

Verification: [[TC-0007]].
EOF

A new requirement "Expose diagnostic counters over UDS" --doc SRS --section "2.5 Interfaces" --owner platform -a priority=could -a verification=analysis >/dev/null
cat >> "$DEMO/items/REQ-0008.md" <<'EOF'

Diagnostic counters (interventions, inhibitions, plausibility faults) shall be readable through UDS service `0x22` on identifiers `0xF1A0`–`0xF1A7`, with a monotonically increasing sequence number.

The counters are intended for fleet analysis and are not part of the safety concept.
EOF

# ------------------------------------------------------------- architecture
A new arch "Radar and camera fusion pipeline" --doc SRS --section "3.1 Architecture" --owner perception -a pattern=pipeline >/dev/null
cat >> "$DEMO/items/ARC-0001.md" <<'EOF'

The perception pipeline fuses radar tracks and camera object lists at 50 Hz. Track association uses a constant-velocity Kalman filter with a 3-sigma gate; the fused object list is published to the safety supervisor with a validity flag per object.

Single-sensor tracks are published separately so the supervisor can apply the confirmation rule of [[REQ-0001]].
EOF

A new arch "Safety supervisor with plausibility monitor" --doc SRS --section "3.1 Architecture" --owner safety -a pattern=monitor-actuator >/dev/null
cat >> "$DEMO/items/ARC-0002.md" <<'EOF'

The supervisor owns the threat state machine, the plausibility monitor and the passive-mode latch. It runs on the lockstep core with a 10 ms cycle and is the only component allowed to publish a non-zero brake request.

It enforces the degradation rule of [[REQ-0004]] and the friction-dependent limit of [[REQ-0005]].
EOF

A new arch "Brake actuator interface" --doc SRS --section "3.1 Architecture" --owner platform -a pattern=driver >/dev/null
cat >> "$DEMO/items/ARC-0003.md" <<'EOF'

Two independent paths to the ESC unit: the CAN request frame and a discrete enable line. The enable line is asserted only while a request is active, so a stuck bus cannot hold the actuator in an intervention.

Timing budget and frame format are driven by [[REQ-0007]].
EOF

# --------------------------------------------------------------- test cases
A new testcase "Stationary target detection at 60 km/h" --doc STP --section "2 Closed-loop HIL" --owner validation -a method=HIL -a level=system >/dev/null
cat >> "$DEMO/items/TC-0001.md" <<'EOF'

1. Place a Euro NCAP vehicle target at 60 m in the ego lane.
2. Accelerate the ego vehicle model to 60 km/h and hold for 2 s.
3. Release the target abruptly and record the first confirmed threat.
4. Repeat 200 times with ±15 cm lateral offset and ±5 % target reflectivity.

**Pass criterion:** detection rate ≥ 99 % and confirmation latency ≤ 250 ms.
EOF

A new testcase "Braking latency measurement" --doc STP --section "2 Closed-loop HIL" --owner validation -a method=HIL -a level=system >/dev/null
cat >> "$DEMO/items/TC-0002.md" <<'EOF'

Stimulate a confirmed threat on the HIL bench and timestamp (a) the confirmation event, (b) the first `AEB_BrkReq` frame with a non-zero request, (c) the actuator response.

Repeat 50 times at 100 % and 70 % bus load.

**Pass criterion:** p99 latency ≤ 120 ms, no sample above 135 ms.
EOF

A new testcase "Two-stage warning sequence" --doc STP --section "3 Bench tests" --owner hmi -a method=bench -a level=component >/dev/null
cat >> "$DEMO/items/TC-0003.md" <<'EOF'

Record cabin audio and cluster video during a scripted intervention at 120 km/h cabin noise. Verify the stage 1 warning precedes the brake request by at least 400 ms, and that stage 2 coincides with it within 50 ms.

**Pass criterion:** both stages present, distinguishable, ordering respected on 10 consecutive runs.
EOF

A new testcase "Plausibility fault injection" --doc STP --section "2 Closed-loop HIL" --owner safety -a method=HIL -a level=system >/dev/null
cat >> "$DEMO/items/TC-0004.md" <<'EOF'

Inject a 1.5 m lateral bias on the camera object list while the radar track stays consistent, and conversely a radar range bias. In each case verify the passive-mode transition, the latch, the NVM record and the `AEB OFF` telltale.

**Pass criterion:** transition within 2 cycles, no automatic intervention while latched, telltale active.
EOF

A new testcase "Wet asphalt deceleration limit" --doc STP --section "4 Proving ground" --owner validation -a method=track -a level=vehicle >/dev/null
cat >> "$DEMO/items/TC-0005.md" <<'EOF'

On a watered basalt surface (measured µ = 0.5 ± 0.1), trigger three interventions at 50, 70 and 90 km/h. Log the requested and achieved deceleration.

**Pass criterion:** requested deceleration ≤ 0.35 g on every run, no wheel lock, no unintended inhibition.
EOF

A new testcase "Event data recording integrity" --doc STP --section "2 Closed-loop HIL" --owner platform -a method=HIL -a level=system >/dev/null
cat >> "$DEMO/items/TC-0006.md" <<'EOF'

Trigger an intervention, cut the supply 150 ms later, restore power and read the record over UDS.

**Pass criterion:** at least 5 s of pre-event data present, timestamps monotonic, record readable without vendor tooling.
EOF

A new testcase "CAN timing under bus load" --doc STP --section "3 Bench tests" --owner platform -a method=bench -a level=component >/dev/null
cat >> "$DEMO/items/TC-0007.md" <<'EOF'

Generate 70 % background bus load with a CAN stress generator and measure `AEB_BrkReq` period and jitter over 10 minutes. Drop three consecutive frames artificially and verify the actuator fails safe within 40 ms.

**Pass criterion:** jitter p99 ≤ 2 ms, no missed frame beyond the budget, fail-safe reaction confirmed.
EOF

A new testcase "UDS diagnostic readout" --doc STP --section "3 Bench tests" --owner platform -a method=bench -a level=component >/dev/null
cat >> "$DEMO/items/TC-0008.md" <<'EOF'

Read identifiers `0xF1A0`–`0xF1A7` before and after a scripted intervention and compare the counter deltas with the bench log.

**Pass criterion:** counters consistent, sequence number strictly increasing.
EOF

# -------------------------------------------------------------------- risks
A new risk "False positive braking on metallic roadside objects" --doc RMF --section "1 Hazard analysis" --owner safety -a severity=high >/dev/null
cat >> "$DEMO/items/RSK-0001.md" <<'EOF'

Guard rails, tunnel joints and overhead signs can produce radar ghost targets that survive a single-sensor confirmation. A false intervention at motorway speed is an uncontrollable-vehicle hazard (severity S3).

Mitigation relies on multi-sensor confirmation ([[REQ-0001]]) and on the plausibility monitor ([[REQ-0004]]). Residual risk is accepted after track testing with an intervention rate below 1 per 100 000 km.
EOF

A new risk "Late actuation due to bus congestion" --doc RMF --section "1 Hazard analysis" --owner platform -a severity=medium >/dev/null
cat >> "$DEMO/items/RSK-0002.md" <<'EOF'

Gateway reconfiguration or a babbling node can delay `AEB_BrkReq` beyond the 120 ms budget, reducing the achievable speed reduction by several km/h.

Mitigated by the 100 Hz publication rate ([[REQ-0007]]) and by the latency budget of [[REQ-0002]]; the residual risk is bounded by the fail-safe reaction on frame loss.
EOF

A new risk "Loss of evidence after a crash" --doc RMF --section "1 Hazard analysis" -a severity=low >/dev/null
cat >> "$DEMO/items/RSK-0003.md" <<'EOF'

If the event data recorder does not flush before power loss, the intervention cannot be reconstructed during field analysis, which weakens the safety argument and the regulatory file.

Mitigated by the 200 ms flush requirement of [[REQ-0006]]; the residual risk is a partially written record, accepted because it never affects vehicle behaviour.
EOF

A new change "Raise AEB_BrkReq publication to 100 Hz" --doc RMF --section "2 Change control" --owner platform -a impact=medium >/dev/null
cat >> "$DEMO/items/CHG-0001.md" <<'EOF'

**Motivation:** the 50 Hz baseline left only 8 ms of margin against the 120 ms budget on the target ECU.

**Change:** publish at 100 Hz, keep the same frame layout, update the DBC and the timing analysis. Affects [[REQ-0007]]; the latency budget of [[REQ-0002]] is unchanged.

**Impact:** gateway load +1.2 %, no change to the actuator interface.
EOF

# -------------------------------------------------------------------- links
A link REQ-0001 implemented_by ARC-0001 >/dev/null
A link REQ-0002 implemented_by ARC-0003 >/dev/null
A link REQ-0004 implemented_by ARC-0002 >/dev/null
A link REQ-0007 implemented_by ARC-0003 >/dev/null

A link REQ-0001 verified_by TC-0001 >/dev/null
A link REQ-0002 verified_by TC-0002 >/dev/null
A link REQ-0003 verified_by TC-0003 >/dev/null
A link REQ-0004 verified_by TC-0004 >/dev/null
A link REQ-0005 verified_by TC-0005 >/dev/null
A link REQ-0006 verified_by TC-0006 >/dev/null
A link REQ-0007 verified_by TC-0007 >/dev/null
A link REQ-0008 verified_by TC-0008 >/dev/null

A link REQ-0005 derived_from REQ-0002 >/dev/null

A link REQ-0001 mitigates RSK-0001 >/dev/null
A link REQ-0004 mitigates RSK-0001 >/dev/null
A link REQ-0002 mitigates RSK-0002 >/dev/null
A link REQ-0007 mitigates RSK-0002 >/dev/null
A link REQ-0006 mitigates RSK-0003 >/dev/null

A link CHG-0001 affects REQ-0007 >/dev/null

# ----------------------------------------------------------------- workflow
approve REQ-0001; approve REQ-0002; approve REQ-0003; approve REQ-0004
approve REQ-0005; approve REQ-0006; approve REQ-0007
approve ARC-0001; approve ARC-0002; approve ARC-0003
verify TC-0001; verify TC-0002; verify TC-0004; verify TC-0005
verify TC-0006; verify TC-0007
A status TC-0003 in_review >/dev/null; A status TC-0003 approved >/dev/null; A status TC-0003 implemented >/dev/null
approve RSK-0001; approve RSK-0002; approve RSK-0003
A status CHG-0001 in_review >/dev/null

echo "demo seeded in $DEMO"
