import { useEffect, useRef, useState } from 'react';

/** The name form of a popover: new project or rename. A refusal from the command is shown under the input. */
export function NamePop(props: {
  title: 'New project' | 'Rename project';
  initial?: string;
  confirm: 'Create project' | 'Save';
  onSubmit(name: string): Promise<void>;
  onCancel(): void;
}) {
  const [name, setName] = useState(props.initial ?? '');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    input.current?.focus();
    input.current?.select();
  }, []);

  async function submit() {
    const trimmed = name.trim();
    if (trimmed === '') {
      input.current?.focus();
      return;
    }
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await props.onSubmit(trimmed);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <h5>{props.title}</h5>
      <div className="np">
        <input
          ref={input}
          type="text"
          maxLength={60}
          placeholder="Project name"
          aria-label="Project name"
          value={name}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') {
              e.preventDefault();
              void submit();
            }
          }}
        />
        {error ? <p className="np-err" role="alert">{error}</p> : null}
        <div className="np-foot">
          <button type="button" className="btn ghost" onClick={props.onCancel}>Cancel</button>
          <button type="button" className="btn accent" onClick={() => void submit()}>{props.confirm}</button>
        </div>
      </div>
    </>
  );
}
