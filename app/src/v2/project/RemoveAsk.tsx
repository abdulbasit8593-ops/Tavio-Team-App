// "Remove from my gallery" asks first. One question for the menu of a tile and the More menu of the viewer alike:
// both call `askRemove`, and the gallery shows this.
import { removeItem, useRemoveAsk } from './actions';
import { Ask } from './Ask';

export function RemoveAsk() {
  const id = useRemoveAsk((s) => s.id);
  const close = () => useRemoveAsk.setState({ id: null });
  if (id === null) return null;
  return (
    <Ask
      title="Remove this from your gallery?"
      description="It stays in the team's history."
      actionLabel="Remove"
      onClose={close}
      onAction={() => {
        void removeItem(id);
        close();
      }}
    />
  );
}
