/* Pure structural/geometric fence validator.
 *
 * Mirrors validateCandidate() in scripts/experimental/qt_reflow_agent.js.
 * No OS calls, no Qt calls: unit-testable anywhere, shared by the payload
 * (live reports) and the injector (--test-gates with canned reports).
 */
#ifndef REFLOW_VALIDATE_H
#define REFLOW_VALIDATE_H

#include "reflow_proto.h"

/* Returns RES_OK and fills *cand, or a RES_* refusal code.
 * On refusal, *detail names the failed fence (static string). */
int reflow_validate(const ReflowReport *report, ReflowCandidate *cand, const char **detail);

/* Locates the four fenced ids (exactly one each). Returns RES_OK or
 * RES_AMBIGUOUS. Lets callers read live geometry before validating. */
int reflow_find_ids(const ReflowReport *r, int *main_i, int *content_i, int *loader_i,
                    int *banner_i);

/* Runs the accept-case plus the five canned mutant rejections
 * (mirror of the agent's test-gates mutations). Returns 0 when the
 * valid candidate is accepted and every mutant is rejected. */
int reflow_test_gates(void);

#endif
