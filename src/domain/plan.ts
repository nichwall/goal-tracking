export type SectionPosition = 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8;
export type CellPosition = 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8;

export type Frequency =
  | Readonly<{ type: "daily" }>
  | Readonly<{ type: "everyNDays"; intervalDays: number }>
  | Readonly<{ type: "oncePerYear" }>
  | Readonly<{ type: "oncePerMonth" }>
  | Readonly<{ type: "twicePerMonth" }>;

export type Task = Readonly<{
  id: string;
  label: string;
  cell: CellPosition;
  frequency: Frequency;
}>;

export type Section = Readonly<{
  id: string;
  position: SectionPosition;
  category: string;
  goal: string;
  tasks: readonly Task[];
}>;

export type GoalPlan = Readonly<{
  schemaVersion: 1;
  planId: string;
  trackingYear: number;
  mainGoal: string;
  sections: readonly Section[];
  sectionsByPosition: Readonly<Record<SectionPosition, Section>>;
  sectionsById: ReadonlyMap<string, Section>;
  tasksById: ReadonlyMap<string, Readonly<{ section: Section; task: Task }>>;
}>;

export type GoalFileConfig = Readonly<{
  goalDataFile: "/run/config/goals.json";
  trackingYear: string | undefined;
}>;

export type GoalFileErrorCode =
  | "CONFIG_MISSING"
  | "CONFIG_INVALID"
  | "FILE_UNREADABLE"
  | "JSON_INVALID"
  | "SCHEMA_INVALID";

export type GoalFileDiagnostic = Readonly<{
  path: string;
  rule: string;
  message: string;
}>;

export class GoalFileError extends Error {
  readonly code: GoalFileErrorCode;
  readonly diagnostics: readonly GoalFileDiagnostic[];
  readonly cause?: unknown;

  constructor(code: GoalFileErrorCode, message: string, diagnostics: readonly GoalFileDiagnostic[] = [], cause?: unknown) {
    super(message);
    this.name = "GoalFileError";
    this.code = code;
    this.diagnostics = Object.freeze([...diagnostics]);
    this.cause = cause;
  }
}
