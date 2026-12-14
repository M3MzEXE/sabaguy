import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type Category = "chat" | "coding" | "vision" | "fast" | "agentic";

export interface Routing {
  chat: string[];
  coding: string[];
  vision: string[];
  fast: string[];
  agentic: string[];
  describe_images: boolean;
  context_windows?: Record<string, number>;
}

export interface AgentConfig {
  max_steps: number;
  max_tokens: number;
  temperature: number;
  system_prompt: string;
  memory_recall_limit: number;
  history_limit: number;
  auto_memory: boolean;
  auto_title: boolean;
  planning: "auto" | "always" | "never";
  verify_command: string;
  compaction_reserve: number;
  context_window_default: number;
}

export interface ScheduledTask {
  id: number;
  title: string;
  prompt: string;
  schedule: TaskSchedule;
  conversation: string;
  enabled: boolean;
  lastRun: string | null;
  nextRun: string | null;
  createdAt: string;
}

export type TaskSchedule =
  | { kind: "once"; at: string }
  | { kind: "daily"; time: string }
  | { kind: "weekly"; weekday: number; time: string }
  | { kind: "interval"; minutes: number };

export interface DirEntry {
  name: string;
  path: string;
  isDir: boolean;
  size: number;
  modified: string | null;
}

export interface GitOutput {
  ok: boolean;
  code: number | null;
  command: string;
  stdout: string;
  stderr: string;
}

export interface UpdateInfo {
  current: string;
  latest: string;
  available: boolean;
  notes: string;
  publishedAt: string;
  installerUrl: string | null;
  installerName: string | null;
  releaseUrl: string;
}

export interface OpenRouterModel {
  id: string;
  name?: string;
  contextLength?: number;
  inputModalities?: string[];
  supportedParameters?: string[];
}

export interface TtsInfo {
  sampleRate: number;
  numSpeakers: number;
  provider: string;
}

export interface TtsAudio {
  path: string;
  url: string;
  sampleRate: number;
  durationMs: number;
  provider: string;
}

export interface ModelFile {
  path: string;
  size: number;
}

export interface StartupState {
  autostart: boolean;
  mode: "window" | "tray";
}

export interface ComputerConfig {
  permission: "ask" | "allowlist" | "deny";
  allowlist: string[];
  screenshot_dir: string;
  confirm_timeout_secs: number;
}

export interface SettingsView {
  providers: {
    openrouter: { baseUrl: string; hasKey: boolean };
    lmstudio: { baseUrl: string; hasKey: boolean };
  };
  routing: Routing;
  web: {
    searchProvider: "builtin" | "searxng" | "brave" | "tavily";
    searxngUrl: string;
    hasBraveKey: boolean;
    hasTavilyKey: boolean;
    hasScrapeKey: boolean;
    scrapeApiBase: string;
  };
  agent: AgentConfig;
  computer: ComputerConfig;
  paths: { configFile: string; dataDir: string; skillsDir: string };
  mcp: McpServerStatus[];
  mcpServers: McpServerConfig[];
  files: { allowed_roots: string[] };
  proactive: {
    enabled: boolean;
    tick_seconds: number;
    auto_run: boolean;
    max_runs_per_hour: number;
  };
  startup: { autostart: boolean; mode: "window" | "tray" };
  version: string;
  link: { enabled: boolean; hasPassword: boolean; port: number; running: boolean };
}

export interface McpServerStatus {
  name: string;
  transport: string;
  connected: boolean;
  tools: string[];
  error: string | null;
}

export interface McpServerConfig {
  name: string;
  transport: string;
  command: string;
  args: string[];
  env: Record<string, string>;
  headers?: Record<string, string>;
  url?: string | null;
  enabled: boolean;
}

export interface LmStudioModelInfo {
  id: string;
  state: string;
  kind: "llm" | "vlm" | "embeddings" | string;
  publisher: string;
  arch: string;
  compatibilityType: string;
  quantization: string;
  maxContextLength: number;
}

export interface Message {
  id: number;
  conversationId: string;
  role: "user" | "assistant" | "tool" | "system";
  content: string;
  toolCalls: unknown | null;
  toolCallId: string | null;
  createdAt: string;
  reactions: string;
  attachments?: string[] | null;
}

export interface ConversationSummary {
  id: string;
  title: string;
  updatedAt: string;
  messageCount: number;
}

export interface Memory {
  id: number;
  text: string;
  tags: string;
  createdAt: string;
  pinned: boolean;
}

export interface SkillSummary {
  name: string;
  description: string;
  kind: "prompt" | "script";
  category: string;
  params: { name: string; description: string; required: boolean; default: string | null }[];
  calls: string[];
  command: string;
}

export interface ToolSpec {
  name: string;
  description: string;
  parameters: unknown;
}

export interface SearchResult {
  title: string;
  url: string;
  snippet: string;
}

export interface PageData {
  url: string;
  finalUrl: string;
  status: number;
  title: string;
  text: string;
  markdown: string;
  links: { text: string; href: string }[];
  tables: string[][][];
  meta: Record<string, string>;
  truncated: boolean;
}

export interface HarnessEvent {
  kind: string;
  data: Record<string, unknown>;
}

export interface PlanStepState {
  index: number;
  title: string;
  status: string;
}

export interface ToolActivity {
  name: string;
  phase: string;
  detail: Record<string, unknown>;
  at: number;
}

export interface PermissionRequest {
  id: string;
  kind: string;
  preview: string;
}

export const api = {
  getSettings: () => invoke<SettingsView>("get_settings_view"),
  saveConfig: (patch: unknown) => invoke<SettingsView>("save_config", { patch }),
  listModels: () =>
    invoke<{ provider: string; id?: string; error?: string }[]>("list_models"),

  lmstudioModels: () => invoke<LmStudioModelInfo[]>("lmstudio_models"),
  lmstudioAction: (action: "load" | "unload" | "download", model: string) =>
    invoke<{
      ok: boolean;
      code: number | null;
      command: string;
      stdout: string;
      stderr: string;
    }>("lmstudio_action", { action, model }),

  newConversation: () => invoke<string>("new_conversation"),
  listConversations: () => invoke<ConversationSummary[]>("list_conversations"),
  loadConversation: (id: string) => invoke<Message[]>("load_conversation", { id }),
  sendMessage: (request: {
    conversation: string;
    text: string;
    category?: Category | null;
    images?: string[];
    audio?: string[];
    model?: string | null;
    regenerate?: boolean;
    thinking?: string | null;
    forcePlan?: boolean;
    call?: boolean;
  }) => invoke<string>("send_message", { request }),
  cancelTurn: (conversation: string) => invoke<boolean>("cancel_turn", { conversation }),
  renameConversation: (id: string, title: string) =>
    invoke<void>("rename_conversation", { id, title }),
  deleteConversation: (id: string) => invoke<void>("delete_conversation", { id }),
  setReaction: (messageId: number, reaction: string) =>
    invoke<void>("set_reaction", { messageId, reaction }),
  editMessage: (conversation: string, messageId: number, text: string) =>
    invoke<void>("edit_message", { conversation, messageId, text }),
  regenerate: (conversation: string, model?: string | null) =>
    invoke<void>("regenerate", { conversation, model }),

  profileGet: () => invoke<Record<string, unknown>>("profile_get"),
  profileMerge: (patch: Record<string, unknown>) =>
    invoke<Record<string, unknown>>("profile_merge", { patch }),

  tasksList: () => invoke<ScheduledTask[]>("tasks_list"),
  taskCreate: (task: Record<string, unknown>) => invoke<ScheduledTask[]>("task_create", { task }),
  taskDelete: (id: number) => invoke<ScheduledTask[]>("task_delete", { id }),
  taskToggle: (id: number, enabled: boolean) =>
    invoke<ScheduledTask[]>("task_toggle", { id, enabled }),

  filesList: (path: string) => invoke<DirEntry[]>("files_list", { path }),
  filesRead: (path: string) => invoke<string>("files_read", { path }),
  filesWrite: (path: string, content: string) =>
    invoke<number>("files_write", { path, content }),
  filesMedia: (path: string) => invoke<string>("files_media", { path }),
  threadWorkspace: (conversation: string) =>
    invoke<string>("thread_workspace", { conversation }),
  modelsList: (prefix = "") => invoke<ModelFile[]>("models_list", { prefix }),
  modelDownload: (path: string, url?: string, bundled?: string) =>
    invoke<number>("model_download", { path, url, bundled }),
  modelDelete: (path: string) => invoke<void>("model_delete", { path }),
  modelExtract: (path: string, dest: string) => invoke<number>("model_extract", { path, dest }),
  ttsInfo: (modelId: string, provider?: string) =>
    invoke<TtsInfo>("tts_info", { modelId, provider }),
  ttsSpeak: (text: string, modelId: string, speakerId?: number, speed?: number, provider?: string) =>
    invoke<TtsAudio>("tts_speak", { text, modelId, speakerId, speed, provider }),
  gitStatus: (repo: string) => invoke<GitOutput>("git_status", { repo }),
  gitDiff: (repo: string, file?: string) => invoke<GitOutput>("git_diff", { repo, file }),
  gitLog: (repo: string) => invoke<GitOutput>("git_log", { repo }),

  checkForUpdates: () => invoke<UpdateInfo>("check_for_updates"),
  installUpdate: (url: string, name: string) => invoke<void>("install_update", { url, name }),
  getStartup: () => invoke<StartupState>("get_startup"),
  setStartup: (autostart: boolean, mode: "window" | "tray") =>
    invoke<StartupState>("set_startup", { autostart, mode }),
  appVersion: () => invoke<string>("app_version"),
  openrouterModels: () => invoke<OpenRouterModel[]>("openrouter_models"),
  openLogs: () => invoke<void>("open_logs"),
  setPaused: (paused: boolean) => invoke<void>("set_paused", { paused }),
  isPaused: () => invoke<boolean>("is_paused"),
  browserPeek: () => invoke<string>("browser_peek"),
  browserHeaded: () => invoke<boolean>("browser_headed"),
  setBrowserHeaded: (headed: boolean) => invoke<void>("set_browser_headed", { headed }),

  listMemories: () => invoke<Memory[]>("list_memories"),
  addMemory: (text: string, tags?: string) => invoke<number>("add_memory", { text, tags }),
  deleteMemory: (id: number) => invoke<void>("delete_memory", { id }),
  pinMemory: (id: number, pinned: boolean) => invoke<void>("pin_memory", { id, pinned }),

  listSkills: () => invoke<SkillSummary[]>("list_skills"),
  deleteSkill: (name: string) => invoke<void>("delete_skill", { name }),
  previewSkill: (name: string, params: Record<string, string>) =>
    invoke<string>("preview_skill", { name, params }),
  runScriptSkill: (name: string, params: Record<string, string>) =>
    invoke<{ ok: boolean; code: number | null; stdout: string; stderr: string }>(
      "run_script_skill",
      { name, params }
    ),

  listTools: () => invoke<ToolSpec[]>("list_tools"),

  webFetch: (url: string) => invoke<PageData>("web_fetch", { url }),
  webSearch: (query: string, count = 5) => invoke<SearchResult[]>("web_search", { query, count }),

  mcpList: () => invoke<McpServerStatus[]>("mcp_list_servers"),
  mcpConnect: (name: string) => invoke<string[]>("mcp_connect", { name }),
  mcpDisconnect: (name: string) => invoke<void>("mcp_disconnect", { name }),

  screenshot: () =>
    invoke<{ dataUrl: string; width: number; height: number; savedPath: string | null }>(
      "computer_screenshot"
    ),
  computerRespond: (id: string, approved: boolean) =>
    invoke<boolean>("computer_respond", { id, approved }),
  computerAbort: () => invoke<void>("computer_abort"),
};

export function onHarnessEvent(handler: (e: HarnessEvent) => void): Promise<UnlistenFn> {
  return listen<HarnessEvent>("harness://event", (event) => handler(event.payload));
}
