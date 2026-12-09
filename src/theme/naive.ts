import {
  buttonDark,
  cardDark,
  checkboxDark,
  commonDark,
  darkTheme,
  switchDark,
  tabsDark,
  inputDark,
  messageDark,
  modalDark,
  selectDark,
  type GlobalTheme,
} from 'naive-ui'

// Include the themes used by the app; each component carries its own internal peers.
export const appDarkTheme: GlobalTheme = {
  name: 'dark',
  common: commonDark,
  Button: buttonDark,
  Card: cardDark,
  Checkbox: checkboxDark,
  ColorPicker: darkTheme.ColorPicker,
  Switch: switchDark,
  Tabs: tabsDark,
  Input: inputDark,
  Message: messageDark,
  Modal: modalDark,
  Select: selectDark,
}
