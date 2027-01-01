import assert from "node:assert/strict";
import test from "node:test";
import { parseGoalPlan } from "../src/adapters/goal-file";

function validPlan(): Record<string, unknown> {
  return {
    schemaVersion: 1,
    planId: "plan",
    trackingYear: 2027,
    mainGoal: "A main goal",
    sections: Array.from({ length: 8 }, (_, index) => ({
      id: `section-${index + 1}`,
      position: index + 1,
      category: `Category ${index + 1}`,
      goal: `Goal ${index + 1}`,
      tasks: [{ id: `task-${index + 1}`, label: "Task", cell: 1, frequency: { type: "daily" } }],
    })),
  };
}

test("parseGoalPlan freezes nested records and does not expose a mutable map through forEach", () => {
  const plan = parseGoalPlan(validPlan(), 2027);
  assert.equal(plan.sections.length, 8);
  assert.equal(plan.sectionsByPosition[1].id, "section-1");
  assert.equal(plan.tasksById.get("task-1")?.section.id, "section-1");
  assert.equal(Object.isFrozen(plan.sections), true);
  assert.equal(Object.isFrozen(plan.sections[0]?.tasks), true);
  assert.throws(() => {
    plan.sectionsById.forEach((_section, _id, index) => {
      (index as Map<string, unknown>).set("injected", {});
    });
  }, /set is not a function/);
  assert.equal(plan.sectionsById.has("injected"), false);
});

test("parseGoalPlan rejects duplicate task ids and cells", () => {
  const plan = validPlan();
  const sections = plan.sections as Array<Record<string, unknown>>;
  const tasks = sections[1]?.tasks as Array<Record<string, unknown>>;
  tasks.push({ id: "task-1", label: "Second task", cell: 1, frequency: { type: "daily" } });
  assert.throws(() => parseGoalPlan(plan, 2027), (error: unknown) => {
    const diagnostics = (error as { diagnostics?: Array<{ rule: string }> }).diagnostics ?? [];
    return diagnostics.some((diagnostic) => diagnostic.rule === "task.id.duplicate") &&
      diagnostics.some((diagnostic) => diagnostic.rule === "task.cell.duplicate");
  });
});

test("parseGoalPlan rejects a file year that differs from the configured year", () => {
  assert.throws(() => parseGoalPlan(validPlan(), 2028), (error: unknown) => {
    const diagnostics = (error as { diagnostics?: Array<{ rule: string }> }).diagnostics ?? [];
    return diagnostics.some((diagnostic) => diagnostic.rule === "trackingYear.matchesConfig");
  });
});

test("parseGoalPlan rejects unsupported schema versions and frequency types", () => {
  const plan = validPlan();
  plan.schemaVersion = 2;
  const sections = plan.sections as Array<Record<string, unknown>>;
  const tasks = sections[0]?.tasks as Array<Record<string, unknown>>;
  tasks[0]!.frequency = { type: "weekly" };
  assert.throws(() => parseGoalPlan(plan, 2027), (error: unknown) => {
    const diagnostics = (error as { diagnostics?: Array<{ rule: string }> }).diagnostics ?? [];
    return diagnostics.some((diagnostic) => diagnostic.rule === "schemaVersion.supported") &&
      diagnostics.some((diagnostic) => diagnostic.rule === "frequency.type.known");
  });
});

test("parseGoalPlan rejects invalid section positions and more than eight tasks", () => {
  const plan = validPlan();
  const sections = plan.sections as Array<Record<string, unknown>>;
  sections[1]!.position = 1;
  const tasks = sections[0]?.tasks as Array<Record<string, unknown>>;
  tasks.push(...Array.from({ length: 8 }, (_, index) => ({
    id: `extra-${index}`, label: "Extra task", cell: (index % 8) + 1, frequency: { type: "daily" },
  })));
  assert.throws(() => parseGoalPlan(plan, 2027), (error: unknown) => {
    const diagnostics = (error as { diagnostics?: Array<{ rule: string }> }).diagnostics ?? [];
    return diagnostics.some((diagnostic) => diagnostic.rule === "section.position.duplicate") &&
      diagnostics.some((diagnostic) => diagnostic.rule === "tasks.count");
  });
});

test("schema diagnostics do not include source text or arbitrary identifier values", () => {
  const plan = validPlan();
  plan.mainGoal = "private source text";
  const sections = plan.sections as Array<Record<string, unknown>>;
  const firstTasks = sections[0]?.tasks as Array<Record<string, unknown>>;
  const secondTasks = sections[1]?.tasks as Array<Record<string, unknown>>;
  secondTasks[0]!.id = "unique-sensitive-id";
  firstTasks[0]!.id = "unique-sensitive-id";
  let caught: unknown;
  try { parseGoalPlan(plan, 2027); } catch (error) { caught = error; }
  assert.ok(caught instanceof Error);
  assert.doesNotMatch(caught.message, /private source text|unique-sensitive-id/);
  const diagnostics = (caught as { diagnostics: Array<{ path: string; message: string }> }).diagnostics;
  assert.doesNotMatch(JSON.stringify(diagnostics), /private source text|unique-sensitive-id/);
});

test("parseGoalPlan requires plain JSON objects and tolerates unspecified extra fields", () => {
  const plan = validPlan();
  plan.futureExtension = { preservedBySource: true };
  assert.equal(parseGoalPlan(plan, 2027).sections.length, 8);
  assert.throws(() => parseGoalPlan(new Date() as unknown, 2027), (error: unknown) => {
    const diagnostics = (error as { diagnostics?: Array<{ rule: string }> }).diagnostics ?? [];
    return diagnostics.some((diagnostic) => diagnostic.rule === "root.object");
  });
});
