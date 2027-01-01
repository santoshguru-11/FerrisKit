/** A file's name and contents. `mime` is only needed for unusual types. */
export interface FileData {
  name: string;
  bytes: Uint8Array;
  mime?: string;
}

export interface Input {
  text?: string;
  /** Paths, or contents you already have in memory. */
  files?: (string | URL | FileData)[];
  /** The tool's options. `tools()` lists them under `inputs`. */
  options?: Record<string, string | number | boolean | null | undefined>;
}

export interface Result {
  text: string;
  /** A formatted version, for the tools that make one. */
  html?: string;
  /** The files the tool made. Nothing is written to disk. */
  files: Required<FileData>[];
  /** Details, such as page counts and sizes. */
  info: Record<string, string>;
}

export interface ToolInput {
  name: string;
  label: string;
  description: string;
  kind: { type: string; options?: string[]; accept?: string[]; language?: string };
  required: boolean;
  /** What the web app's form starts with. For some options this is only an example. */
  default: string | null;
}

export interface ToolInfo {
  id: string;
  name: string;
  category: string;
  description: string;
  keywords: string[];
  /** Other names for the tool, with some options already set. */
  aliases: { id: string; description: string; preset_params: [string, string][] }[];
  inputs: ToolInput[];
}

/** A tool could not do its job. The message says why. */
export class FerrisKitError extends Error {}

/** Runs one tool. It finishes before returning, so use a worker thread for big files in a server. */
export function run(tool: string, input?: Input): Result;

/** Every tool, with its options. */
export function tools(): ToolInfo[];
