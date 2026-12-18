import { useUi } from '../state/ui';

export function Toast() {
  const toast = useUi((s) => s.toast);
  const action = useUi((s) => s.toastAction);
  return (
    <div className="toast" role="status" hidden={toast == null}>
      {toast}
      {toast != null && action && (
        <button
          type="button"
          className="toast-act"
          onClick={() => {
            useUi.getState().hush();
            action.run();
          }}
        >
          {action.label}
        </button>
      )}
    </div>
  );
}
