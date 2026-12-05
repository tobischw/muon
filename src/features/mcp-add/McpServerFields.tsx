import { KeyRound, Plus, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import { namedSecrets, SCOPE_OPTIONS, type FormRow, type McpServerForm, type Transport } from "./form";

interface McpServerFieldsProps {
  form: McpServerForm;
  onChange: (form: McpServerForm) => void;
}

const TRANSPORTS: { value: Transport; label: string }[] = [
  { value: "stdio", label: "Command" },
  { value: "http", label: "URL" },
];

/** Name, command line or URL, env vars or headers (each can be a secret), and where it's added. */
export function McpServerFields({ form, onChange }: McpServerFieldsProps) {
  const set = (patch: Partial<McpServerForm>) => onChange({ ...form, ...patch });
  const setRow = (i: number, patch: Partial<FormRow>) => set({ rows: form.rows.map((r, j) => (j === i ? { ...r, ...patch } : r)) });
  const rowNoun = form.transport === "http" ? "header" : "variable";

  return (
    <div className="flex flex-col gap-3">
      <Input value={form.name} onChange={(e) => set({ name: e.target.value })} placeholder="Name, e.g. linear" aria-label="Name" />
      <div className="flex flex-col gap-2">
        <Choice options={TRANSPORTS} value={form.transport} onChange={(transport) => set({ transport })} />
        {form.transport === "stdio" ? (
          <Input
            value={form.commandLine}
            onChange={(e) => set({ commandLine: e.target.value })}
            placeholder="uvx mcp-server-fetch"
            aria-label="Command line"
            className="font-mono"
          />
        ) : (
          <Input value={form.url} onChange={(e) => set({ url: e.target.value })} placeholder="https://mcp.example.com/mcp" aria-label="URL" className="font-mono" />
        )}
      </div>
      <ul className="flex flex-col gap-1.5">
        {form.rows.map((row, i) => (
          <li key={i} className="flex items-center gap-1.5">
            <Input
              value={row.key}
              onChange={(e) => setRow(i, { key: e.target.value })}
              placeholder={form.transport === "http" ? "Header" : "NAME"}
              aria-label={`${rowNoun} name`}
              className="w-2/5 font-mono"
            />
            <Input
              type={row.secret ? "password" : "text"}
              value={row.value}
              onChange={(e) => setRow(i, { value: e.target.value })}
              placeholder={row.secret ? "Secret" : "Value"}
              aria-label={`${rowNoun} value`}
              className="flex-1 font-mono"
            />
            <Button
              size="icon-sm"
              variant="ghost"
              aria-label="Secret"
              aria-pressed={row.secret}
              title={row.secret ? "Kept in Muon’s config, not in the file" : "Make it a secret"}
              onClick={() => setRow(i, { secret: !row.secret })}
              className={cn(!row.secret && "text-muted-foreground")}
            >
              <KeyRound />
            </Button>
            <Button size="icon-sm" variant="ghost" aria-label={`Remove ${rowNoun}`} onClick={() => set({ rows: form.rows.filter((_, j) => j !== i) })}>
              <X />
            </Button>
          </li>
        ))}
        <li>
          <Button size="sm" variant="ghost" onClick={() => set({ rows: [...form.rows, { key: "", value: "", secret: false }] })} className="text-muted-foreground">
            <Plus />
            {form.transport === "http" ? "Header" : "Environment variable"}
          </Button>
        </li>
      </ul>
      <SecretInputs names={namedSecrets(form)} values={form.secretValues} onChange={(secretValues) => set({ secretValues })} />
      <Choice options={SCOPE_OPTIONS} value={form.scope} onChange={(scope) => set({ scope })} />
    </div>
  );
}

interface SecretInputsProps {
  names: string[];
  values: Record<string, string>;
  onChange: (values: Record<string, string>) => void;
}

/** A password field for each secret the definition names. */
export function SecretInputs({ names, values, onChange }: SecretInputsProps) {
  if (names.length === 0) return null;
  return (
    <ul className="flex flex-col gap-1.5">
      {names.map((name) => (
        <li key={name} className="flex items-center gap-2">
          <KeyRound className="size-3.5 shrink-0 text-muted-foreground" />
          <span className="w-2/5 truncate font-mono text-xs">{name}</span>
          <Input
            type="password"
            value={values[name] ?? ""}
            onChange={(e) => onChange({ ...values, [name]: e.target.value })}
            placeholder="Secret"
            aria-label={name}
            className="flex-1 font-mono"
          />
        </li>
      ))}
    </ul>
  );
}

interface ChoiceProps<T extends string> {
  options: { value: T; label: string }[];
  value: T;
  onChange: (value: T) => void;
}

/** A small segmented choice. */
export function Choice<T extends string>({ options, value, onChange }: ChoiceProps<T>) {
  return (
    <div className="flex gap-1">
      {options.map((option) => (
        <Button
          key={option.value}
          size="sm"
          variant={value === option.value ? "secondary" : "ghost"}
          aria-pressed={value === option.value}
          onClick={() => onChange(option.value)}
          className="h-7"
        >
          {option.label}
        </Button>
      ))}
    </div>
  );
}
