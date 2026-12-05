/** What every control gets: ids for its label/description, and how to commit a new value. */
export interface ControlProps<T> {
  /** The element the setting's <label> points at. */
  id: string;
  /** For groups (radio, list) that are named by the label instead. */
  labelId: string;
  describedBy?: string;
  value: T;
  onChange: (value: T) => void;
}
