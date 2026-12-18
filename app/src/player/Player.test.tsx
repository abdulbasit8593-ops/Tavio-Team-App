import { fireEvent, render, screen } from '@testing-library/react';
import { Player } from './Player';

test('a missing file is said in words', () => {
  render(<Player src={null} missing />);
  expect(screen.getByText('This video is not on this computer yet.')).toBeTruthy();
});
test('a video error switches to the same message', () => {
  const { container } = render(<Player src="http://media.localhost/proxy/x.mp4" missing={false} />);
  fireEvent.error(container.querySelector('video')!);
  expect(screen.getByText('This video is not on this computer yet.')).toBeTruthy();
});
