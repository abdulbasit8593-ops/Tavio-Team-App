import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, expect, test } from 'vitest';
import seedance from '../../../crates/core/manifests/seedance-2.5.json';
import type { AppInfo, Row } from '../lib/ipc';
import type { Manifest } from '../lib/manifest';
import { emptyDraft } from '../lib/manifest';
import { STATUS } from '../lib/tileIndex';
import { useComposer } from '../state/composer';
import { RecordView } from './RecordView';

// The record under the stage says whether the original is in the team's Drive archive (the server checked Drive's
// copy), and never where it is.

const info: AppInfo = { name: 'Tavio Generator', version: '0', bench: false, simulate: false, scheme_base: 'http://media.localhost', loopback_base: 'http://127.0.0.1:1', default_transport: 'scheme', mode: 'local' };
const manifest = seedance as unknown as Manifest;

function row(over: Partial<Row>): Row {
  return {
    id: 9, project_id: 1, created_at: 1_700_000_000, status: STATUS.done, progress: 100, mode: 'text', prompt: 'A cat', params_json: '{}',
    width: 720, height: 1280, duration_ms: 5_000, resolution: 0, has_audio: true, downloaded: false, error_code: null, error_reason: null,
    poster: null, preview: null, proxy: null, model: 'seedance-2.5', download_path: null, refs: [],
    ...over,
  };
}

beforeEach(() => {
  useComposer.setState({ model: { manifest, caps: [] }, draft: emptyDraft(manifest), flash: 0 });
});
afterEach(cleanup);

test('a finished video the server archived says "Archived to Drive"', () => {
  const { container } = render(<RecordView info={info} row={row({ archived: true })} />);
  expect(screen.getByText('Archived to Drive')).toBeTruthy();
  expect(screen.queryByText('Not in Drive yet')).toBeNull();
  // the line sits in the record's facts, with its folder icon
  expect(screen.getByText('Archived to Drive').closest('.d-meta')).toBeTruthy();
  expect(container.textContent).not.toMatch(/drive\.google\.com|https?:\/\//);
});

test('a finished video not in Drive yet says "Not in Drive yet"', () => {
  for (const archived of [false, undefined]) {
    const { unmount } = render(<RecordView info={info} row={row({ archived })} />);
    expect(screen.getByText('Not in Drive yet')).toBeTruthy();
    expect(screen.queryByText('Archived to Drive')).toBeNull();
    unmount();
  }
});

test('a video that is not finished says nothing about Drive', () => {
  for (const status of [STATUS.queued, STATUS.submitting, STATUS.running, STATUS.downloading, STATUS.processing, STATUS.failed, STATUS.cancelled]) {
    const { unmount } = render(<RecordView info={info} row={row({ status, archived: status === STATUS.failed })} />);
    expect(screen.queryByText('Archived to Drive')).toBeNull();
    expect(screen.queryByText('Not in Drive yet')).toBeNull();
    unmount();
  }
});
