// One Google icon (Material Symbols, the rounded set, weight 400). Each file brings in the icons it draws:
//
//   import lock from '@material-symbols/svg-400/rounded/lock.svg?raw';
//   import lockFilled from '@material-symbols/svg-400/rounded/lock-fill.svg?raw';
//   <Sym svg={lock} size={16} />
//
// The names are the ones on https://fonts.google.com/icons, written as there (`folder_open.svg`); `-fill` at the end is
// the filled shape (`folder_open-fill.svg`). The icon takes the colour of the text around it. Only the icons a file imports end up in the app.
import './sym.css';

export function Sym({ svg, size = 20, className, title }: { svg: string; size?: number; className?: string; title?: string }) {
  return (
    <span
      className={className ? `sym ${className}` : 'sym'}
      style={{ width: size, height: size }}
      role={title ? 'img' : undefined}
      aria-label={title}
      aria-hidden={title ? undefined : true}
      dangerouslySetInnerHTML={{ __html: svg }}
    />
  );
}
