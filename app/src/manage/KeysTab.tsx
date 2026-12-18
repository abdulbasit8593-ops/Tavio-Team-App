import { useState } from 'react';
import { ago } from '../lib/format';
import { maskedKey, providerName, SPEND_COLUMNS, usd } from '../lib/manage';
import type { Key, KeyPatch } from '../lib/manage';
import { Icon } from '../ui/Icon';
import { Opt, Pop } from '../ui/Pop';
import { Confirm, Glyph } from './parts';

/** The row's menu: Make default, Replace key, Switch off / Switch on (with its one-line question). */
function KeyMenu(props: { k: Key; onPatch(patch: KeyPatch): void; onReplace(): void }) {
  const { k } = props;
  const [open, setOpen] = useState(false);
  const [asking, setAsking] = useState(false);

  function close() {
    setOpen(false);
    setAsking(false);
  }

  const switching = k.enabled ? 'Switch off' : 'Switch on';
  return (
    <Pop
      label={`Menu for ${k.label}`}
      side="bottom-end"
      open={open}
      onOpenChange={(o) => {
        setOpen(o);
        if (!o) setAsking(false);
      }}
      trigger={
        <button type="button" className={open ? 'ib2 open' : 'ib2'} aria-label={`More for ${k.label}`}>
          <Icon name="more" />
        </button>
      }
    >
      {asking ? (
        <Confirm
          text={k.enabled
            ? `Switch off ${k.label}? No videos go to it until you switch it on.`
            : `Switch on ${k.label}? Videos can go to it again.`}
          action={switching}
          onConfirm={() => {
            close();
            props.onPatch({ enabled: !k.enabled });
          }}
          onCancel={close}
        />
      ) : (
        <>
          {k.is_default || !k.enabled ? null : (
            <Opt onSelect={() => { close(); props.onPatch({ default: true }); }}>Make default</Opt>
          )}
          <Opt onSelect={() => { close(); props.onReplace(); }}>Replace key</Opt>
          <Opt onSelect={() => setAsking(true)}>{switching}</Opt>
        </>
      )}
    </Pop>
  );
}

/** The last balance the server read, when, and a button that reads it now. */
function Balance(props: { k: Key; onRefresh(): Promise<void> }) {
  const { k } = props;
  const [busy, setBusy] = useState(false);
  async function refresh() {
    if (busy) return;
    setBusy(true);
    try {
      await props.onRefresh();
    } finally {
      setBusy(false);
    }
  }
  return (
    <span className="mg-bal">
      <span className="mg-who">
        <b>{usd(k.balance_usd)}</b>
        <small>{k.balance_at == null ? 'Not read yet' : ago(Math.floor(k.balance_at / 1000), Date.now())}</small>
      </span>
      <button type="button" className="ib2" aria-label={`Read the balance of ${k.label} now`} disabled={busy} onClick={() => void refresh()}>
        {busy ? <span className="spin" /> : <Glyph name="refresh" />}
      </button>
    </span>
  );
}

/** Each provider key: provider, label (and Default), the last four characters, status, balance, people and spend. */
export function KeysTab(props: {
  keys: Key[];
  onPatch(key: Key, patch: KeyPatch): Promise<void>;
  onReplace(key: Key): void;
  onRefresh(key: Key): Promise<void>;
}) {
  if (props.keys.length === 0) {
    return (
      <div className="empty mg-empty">
        <b>No keys yet.</b>
        <span>Press Add key to add a Revana or Kie key.</span>
      </div>
    );
  }
  return (
    <table className="mg-table mg-keys">
      <thead>
        <tr>
          <th>Provider</th>
          <th>Key</th>
          <th>Status</th>
          <th>Balance</th>
          <th className="num">People</th>
          {SPEND_COLUMNS.map((c) => <th key={c.field} className="num">{c.label}</th>)}
          <th><span className="mg-sr">Actions</span></th>
        </tr>
      </thead>
      <tbody>
        {props.keys.map((k) => (
          <tr key={k.id} className={k.enabled ? undefined : 'off'}>
            <td className="dim">{providerName(k.provider)}</td>
            <td>
              <span className="mg-who">
                <span className="mg-line">
                  <b>{k.label}</b>
                  {k.is_default ? <span className="mg-badge">Default</span> : null}
                </span>
                <small>{maskedKey(k.key_last4)}</small>
              </span>
            </td>
            <td className={!k.enabled ? 'dim' : k.last_fault ? 'bad' : undefined}>
              {!k.enabled ? 'Off' : k.last_fault ?? 'On'}
            </td>
            <td><Balance k={k} onRefresh={() => props.onRefresh(k)} /></td>
            <td className="num">{k.people}</td>
            {SPEND_COLUMNS.map((c) => <td key={c.field} className="num">{usd(k[c.field])}</td>)}
            <td className="act">
              <KeyMenu k={k} onPatch={(patch) => void props.onPatch(k, patch)} onReplace={() => props.onReplace(k)} />
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
